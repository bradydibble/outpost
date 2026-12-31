use outpost_core::{
    FloatingPlacement, FocusPolicy, FrameId, FrameScheduler, LayoutMode, NewWindowPlacement, Point,
    Rect, SceneTarget, SurfaceId, TileTree, View, ViewMode, WindowId, Workspace, WorkspaceId,
    overview_viewports,
};

const OUTPUT: Rect = Rect::new(0, 0, 1600, 900);
const WORK: Rect = Rect::new(72, 0, 1528, 900);

#[test]
fn session_lock_can_temporarily_claim_the_complete_output() {
    let mut workspace = Workspace::new(WorkspaceId(1), "Work", OUTPUT, 72);
    assert_eq!(workspace.work_area(), WORK);
    workspace.set_rail_width(0);
    assert_eq!(workspace.work_area(), OUTPUT);
    workspace.set_rail_width(72);
    assert_eq!(workspace.work_area(), WORK);
}

#[test]
fn dynamic_overview_layout_preserves_complete_workspace_aspect_ratio() {
    let output = Rect::new(0, 0, 1280, 800);
    for count in 1..=12 {
        let views = overview_viewports(output, count);
        assert_eq!(views.len(), count);
        for (index, view) in views.iter().enumerate() {
            assert_eq!(view.width * 10, view.height * 16, "count {count}");
            assert!(view.x >= output.x && view.y >= output.y);
            assert!(view.right() <= output.right() && view.bottom() <= output.bottom());
            for other in views.iter().skip(index + 1) {
                assert!(
                    !view.intersects(*other),
                    "count {count}: {view:?} overlaps {other:?}"
                );
            }
        }
    }

    assert_eq!(
        overview_viewports(output, 3),
        vec![
            Rect::new(178, 98, 432, 270),
            Rect::new(670, 98, 432, 270),
            Rect::new(424, 400, 432, 270),
        ]
    );
    assert_eq!(
        overview_viewports(output, 4),
        vec![
            Rect::new(178, 98, 432, 270),
            Rect::new(670, 98, 432, 270),
            Rect::new(178, 400, 432, 270),
            Rect::new(670, 400, 432, 270),
        ]
    );
}

// 1280x800 at 150 percent, 1920x1200 at 175 percent, 1920x1080 at 175 percent, 1280x800.
#[test]
fn captions_of_the_overview_stay_above_the_footer() {
    for (width, height) in [(853, 533), (1097, 686), (1097, 617), (1280, 800)] {
        for count in 1..=12 {
            for view in overview_viewports(Rect::new(0, 0, width, height), count) {
                assert!(
                    view.bottom() + 28 <= height - 84,
                    "{width}x{height}, {count} Workspaces: {view:?}"
                );
            }
        }
    }
}

fn window(id: u64) -> WindowId {
    WindowId(id)
}

fn workspace() -> Workspace {
    Workspace::new(WorkspaceId(1), "Workspace 1", OUTPUT, 72)
}

#[test]
fn new_workspaces_default_to_floating_layout() {
    assert_eq!(workspace().layout_mode(), LayoutMode::Floating);
    assert_eq!(workspace().focus_policy(), FocusPolicy::Pointer);
    assert_eq!(
        workspace().new_window_placement(),
        NewWindowPlacement::Efficient
    );
}

#[test]
fn newly_mapped_windows_are_focused_and_raised_under_every_focus_policy() {
    for policy in [FocusPolicy::Click, FocusPolicy::Pointer] {
        let mut workspace = workspace();
        workspace.set_focus_policy(policy);
        workspace
            .map_window(window(1), Rect::new(240, 140, 700, 500))
            .unwrap();
        workspace
            .map_window(window(2), Rect::new(240, 140, 700, 500))
            .unwrap();
        assert_eq!(workspace.focused(), Some(window(2)));
        assert_eq!(workspace.stack().last(), Some(&window(2)));

        if policy == FocusPolicy::Pointer {
            workspace.pointer_enter(window(1)).unwrap();
            assert_eq!(workspace.focused(), Some(window(1)));
        }
    }
}

#[test]
fn efficient_placement_minimizes_overlap_and_ignores_minimized_windows() {
    let mut workspace = workspace();
    let requested = Rect::new(300, 200, 600, 400);
    workspace.map_window(window(1), requested).unwrap();
    workspace.map_window(window(2), requested).unwrap();
    let first = workspace.window_geometry(window(1)).unwrap();
    let second = workspace.window_geometry(window(2)).unwrap();
    assert_ne!(second, first);
    assert!(!first.intersects(second));
    let overlap = |a: Rect, b: Rect| {
        i64::from((a.right().min(b.right()) - a.x.max(b.x)).max(0))
            * i64::from((a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0))
    };
    assert!(overlap(first, second) < first.area());

    workspace.set_minimized(window(1), true).unwrap();
    workspace.set_minimized(window(2), true).unwrap();
    workspace.map_window(window(3), requested).unwrap();
    assert_eq!(workspace.window_geometry(window(3)), Some(requested));
}

#[test]
fn stacked_placement_produces_a_bounded_card_cascade() {
    let mut workspace = workspace();
    workspace.set_new_window_placement(NewWindowPlacement::Stacked);
    let requested = Rect::new(300, 160, 700, 500);
    for id in 1..=7 {
        workspace.map_window(window(id), requested).unwrap();
    }
    assert_eq!(workspace.window_geometry(window(1)), Some(requested));
    assert_eq!(
        workspace.window_geometry(window(2)),
        Some(Rect::new(336, 196, 700, 500))
    );
    assert_eq!(workspace.window_geometry(window(7)), Some(requested));
    for id in 1..=7 {
        let geometry = workspace.window_geometry(window(id)).unwrap();
        assert!(geometry.x >= WORK.x && geometry.right() <= WORK.right());
        assert!(geometry.y >= WORK.y && geometry.bottom() <= WORK.bottom());
    }
}

#[test]
fn required_tiled_layouts_cover_the_complete_work_area() {
    for count in 1..=64 {
        let mut tree = TileTree::default();
        for id in 1..=count {
            tree.insert(window(id as u64), WORK).unwrap();
        }
        let layout = tree.layout(WORK);
        assert_eq!(layout.len(), count);
        assert_eq!(
            layout.iter().map(|(_, rect)| rect.area()).sum::<i64>(),
            WORK.area()
        );
        for (index, (_, rect)) in layout.iter().enumerate() {
            assert!(!rect.is_empty());
            for (_, other) in layout.iter().skip(index + 1) {
                assert!(!rect.intersects(*other));
            }
        }
    }

    let mut tree = TileTree::default();
    for id in 1..=3 {
        tree.insert(window(id), WORK).unwrap();
    }
    assert_eq!(
        tree.layout(WORK),
        vec![
            (window(1), Rect::new(72, 0, 764, 900)),
            (window(2), Rect::new(836, 0, 764, 450)),
            (window(3), Rect::new(836, 450, 764, 450)),
        ]
    );
}

#[test]
fn close_collapses_the_sibling_branch_and_swap_preserves_geometry() {
    let mut tree = TileTree::default();
    for id in 1..=3 {
        tree.insert(window(id), WORK).unwrap();
    }
    let before = tree.layout(WORK);
    tree.swap(window(1), window(3)).unwrap();
    let after = tree.layout(WORK);
    assert_eq!(before[0].1, after[0].1);
    assert_eq!(after[0].0, window(3));
    tree.remove(window(2)).unwrap();
    assert_eq!(
        tree.layout(WORK),
        vec![
            (window(3), Rect::new(72, 0, 764, 900)),
            (window(1), Rect::new(836, 0, 764, 900)),
        ]
    );
}

#[test]
fn floating_click_raises_but_pointer_focus_does_not() {
    let mut workspace = workspace();
    workspace
        .map_window(window(1), Rect::new(200, 100, 700, 600))
        .unwrap();
    workspace
        .map_window(window(2), Rect::new(500, 200, 700, 600))
        .unwrap();
    workspace.set_layout_mode(LayoutMode::Floating);
    workspace.click_window(window(1)).unwrap();
    assert_eq!(workspace.stack(), &[window(2), window(1)]);
    workspace.set_focus_policy(FocusPolicy::Pointer);
    workspace.pointer_enter(window(2)).unwrap();
    assert_eq!(workspace.focused(), Some(window(2)));
    assert_eq!(workspace.stack(), &[window(2), window(1)]);
}

#[test]
fn floating_placements_fill_and_restore_the_work_area() {
    let mut workspace = workspace();
    let original = Rect::new(240, 120, 700, 600);
    workspace.map_window(window(1), original).unwrap();

    workspace
        .set_floating_placement(window(1), FloatingPlacement::LeftHalf)
        .unwrap();
    assert_eq!(
        workspace.window_geometry(window(1)),
        Some(Rect::new(72, 0, 764, 900))
    );
    assert_eq!(
        workspace.floating_placement(window(1)),
        Some(FloatingPlacement::LeftHalf)
    );

    workspace
        .set_floating_placement(window(1), FloatingPlacement::TopLeftQuarter)
        .unwrap();
    assert_eq!(
        workspace.window_geometry(window(1)),
        Some(Rect::new(72, 0, 764, 450))
    );

    workspace
        .set_floating_placement(window(1), FloatingPlacement::TopRightQuarter)
        .unwrap();
    assert_eq!(
        workspace.window_geometry(window(1)),
        Some(Rect::new(836, 0, 764, 450))
    );

    workspace
        .set_floating_placement(window(1), FloatingPlacement::RightHalf)
        .unwrap();
    assert_eq!(
        workspace.window_geometry(window(1)),
        Some(Rect::new(836, 0, 764, 900))
    );

    workspace
        .set_floating_placement(window(1), FloatingPlacement::Maximized)
        .unwrap();
    assert_eq!(workspace.window_geometry(window(1)), Some(WORK));

    workspace
        .set_floating_placement(window(1), FloatingPlacement::Normal)
        .unwrap();
    assert_eq!(workspace.window_geometry(window(1)), Some(original));
    assert_eq!(
        workspace.floating_placement(window(1)),
        Some(FloatingPlacement::Normal)
    );
}

#[test]
fn minimize_preserves_floating_geometry_and_restores_focus_and_stack() {
    let mut workspace = workspace();
    let first = Rect::new(180, 90, 600, 500);
    let second = Rect::new(420, 180, 700, 560);
    workspace.map_window(window(1), first).unwrap();
    workspace.map_window(window(2), second).unwrap();
    let placed_second = workspace.window_geometry(window(2)).unwrap();

    workspace.set_minimized(window(2), true).unwrap();
    assert_eq!(workspace.window_geometry(window(2)), None);
    assert_eq!(workspace.focused(), Some(window(1)));
    assert_eq!(workspace.is_minimized(window(2)), Some(true));

    workspace.set_minimized(window(2), false).unwrap();
    assert_eq!(workspace.window_geometry(window(2)), Some(placed_second));
    assert_eq!(workspace.focused(), Some(window(2)));
    assert_eq!(workspace.stack().last(), Some(&window(2)));
}

#[test]
fn minimized_tiles_collapse_without_losing_their_restore_slot() {
    let mut workspace = workspace();
    for id in 1..=3 {
        workspace
            .map_window(window(id), Rect::new(200, 100, 700, 600))
            .unwrap();
    }
    workspace.set_layout_mode(LayoutMode::Tiled);
    let original = workspace.window_geometry(window(2)).unwrap();

    workspace.set_minimized(window(2), true).unwrap();
    assert_eq!(workspace.window_geometry(window(2)), None);
    let visible_area = [window(1), window(3)]
        .into_iter()
        .map(|id| workspace.window_geometry(id).unwrap().area())
        .sum::<i64>();
    assert_eq!(visible_area, WORK.area());

    workspace.set_minimized(window(2), false).unwrap();
    assert_eq!(workspace.window_geometry(window(2)), Some(original));
}

#[test]
fn minimizing_the_final_visible_window_reveals_the_empty_state() {
    let mut workspace = workspace();
    workspace
        .map_window(window(1), Rect::new(200, 100, 700, 600))
        .unwrap();
    workspace.set_minimized(window(1), true).unwrap();
    assert!(
        workspace
            .scene_plan()
            .entries()
            .iter()
            .any(|entry| { entry.target == SceneTarget::EmptyState })
    );
    assert!(
        workspace
            .scene_plan()
            .entries()
            .iter()
            .all(|entry| { entry.target != SceneTarget::Client(window(1)) })
    );
}

#[test]
fn scene_order_is_also_the_hit_test_order() {
    let mut workspace = workspace();
    workspace
        .map_window(window(1), Rect::new(200, 100, 700, 600))
        .unwrap();
    workspace.set_layout_mode(LayoutMode::Floating);
    workspace
        .add_popup(SurfaceId(10), window(1), Rect::new(300, 200, 240, 180))
        .unwrap();
    workspace.add_overlay(SurfaceId(11), Rect::new(900, 20, 300, 80));
    workspace.set_modal(Some((SurfaceId(12), Rect::new(500, 250, 500, 300))));
    let plan = workspace.scene_plan();
    assert_eq!(
        plan.entries()
            .iter()
            .map(|entry| entry.target)
            .collect::<Vec<_>>(),
        vec![
            SceneTarget::Wallpaper,
            SceneTarget::Rail,
            SceneTarget::Client(window(1)),
            SceneTarget::Popup {
                surface: SurfaceId(10),
                owner: window(1),
            },
            SceneTarget::Overlay(SurfaceId(11)),
            SceneTarget::Scrim,
            SceneTarget::Modal(SurfaceId(12)),
        ]
    );
    assert_eq!(
        plan.hit_test(Point::new(600.0, 300.0)),
        Some(SceneTarget::Modal(SurfaceId(12)))
    );
    assert_eq!(
        plan.hit_test(Point::new(400.0, 300.0)),
        Some(SceneTarget::Scrim)
    );
}

#[test]
fn popup_geometry_and_lifecycle_update_the_authoritative_scene() {
    let mut workspace = workspace();
    workspace
        .map_window(window(1), Rect::new(100, 100, 900, 600))
        .unwrap();
    workspace
        .add_popup(SurfaceId(20), window(1), Rect::new(300, 200, 240, 180))
        .unwrap();
    assert_eq!(
        workspace.scene_plan().hit_test(Point::new(320.0, 220.0)),
        Some(SceneTarget::Popup {
            surface: SurfaceId(20),
            owner: window(1),
        })
    );
    workspace
        .update_popup(SurfaceId(20), Rect::new(600, 400, 240, 180))
        .unwrap();
    assert_eq!(
        workspace.scene_plan().hit_test(Point::new(620.0, 420.0)),
        Some(SceneTarget::Popup {
            surface: SurfaceId(20),
            owner: window(1),
        })
    );
    workspace.remove_popup(SurfaceId(20)).unwrap();
    assert!(workspace.remove_popup(SurfaceId(20)).is_err());
    assert!(workspace.scene_plan().entries().iter().all(|entry| {
        !matches!(
            entry.target,
            SceneTarget::Popup {
                surface: SurfaceId(20),
                ..
            }
        )
    }));
}

#[test]
fn final_close_reveals_the_real_empty_state() {
    let mut workspace = workspace();
    workspace
        .map_window(window(1), Rect::new(200, 100, 700, 600))
        .unwrap();
    workspace.unmap_window(window(1)).unwrap();
    assert_eq!(workspace.focused(), None);
    assert!(workspace.stack().is_empty());
    assert!(
        workspace
            .scene_plan()
            .entries()
            .iter()
            .any(|entry| entry.target == SceneTarget::EmptyState)
    );
}

#[test]
fn work_and_overview_use_the_same_frame_identity_and_inverse_transform() {
    let frame = FrameId {
        workspace: WorkspaceId(2),
        revision: 41,
    };
    let work = View {
        frame,
        mode: ViewMode::Work,
        viewport: OUTPUT,
        source: OUTPUT,
    };
    let viewport = overview_viewports(OUTPUT, 2)[1];
    let overview = View {
        frame,
        mode: ViewMode::Overview,
        viewport,
        source: OUTPUT,
    };
    assert_eq!(work.frame, overview.frame);
    assert_eq!(
        overview.output_to_workspace(Point::new(
            f64::from(viewport.x) + f64::from(viewport.width) / 2.0,
            f64::from(viewport.y) + f64::from(viewport.height) / 2.0,
        )),
        Some(Point::new(800.0, 450.0))
    );
}

#[test]
fn scheduler_coalesces_damage_and_is_truly_idle() {
    let first = WorkspaceId(1);
    let second = WorkspaceId(2);
    let mut scheduler = FrameScheduler::default();
    scheduler.set_visible([first]);
    assert!(!scheduler.frame_needed());
    scheduler.damage(first, Rect::new(0, 0, 10, 10), true);
    scheduler.damage(first, Rect::new(90, 90, 10, 10), false);
    scheduler.damage(second, Rect::new(0, 0, 50, 50), true);
    assert!(scheduler.frame_needed());
    let result = scheduler.finish_frame();
    assert_eq!(result.rendered, vec![(first, Rect::new(0, 0, 100, 100))]);
    assert_eq!(result.callbacks, vec![first]);
    assert!(!scheduler.frame_needed());
    assert!(scheduler.finish_frame().rendered.is_empty());
    scheduler.set_visible([first, second]);
    assert!(scheduler.frame_needed());
    let result = scheduler.finish_frame();
    assert_eq!(result.rendered, vec![(second, Rect::new(0, 0, 50, 50))]);
    assert_eq!(result.callbacks, vec![second]);
    assert!(!scheduler.frame_needed());
}

#[test]
fn output_resize_reflows_managed_placements_and_clamps_floating_windows() {
    let mut workspace = workspace();
    workspace
        .map_window(window(1), Rect::new(1300, 700, 500, 400))
        .unwrap();
    workspace
        .map_window(window(2), Rect::new(200, 100, 700, 600))
        .unwrap();
    workspace
        .set_floating_placement(window(2), FloatingPlacement::Maximized)
        .unwrap();

    workspace.resize_output(Rect::new(0, 0, 1280, 720));

    let work_area = workspace.work_area();
    assert_eq!(workspace.window_geometry(window(2)), Some(work_area));
    let first = workspace.window_geometry(window(1)).unwrap();
    assert!(first.x >= work_area.x && first.y >= work_area.y);
    assert!(first.x + first.width <= work_area.x + work_area.width);
    assert!(first.y + first.height <= work_area.y + work_area.height);
}

#[test]
fn modal_popups_receive_input_above_their_owner_and_disappear_with_it() {
    let mut workspace = workspace();
    let modal = SurfaceId(100);
    let popup = SurfaceId(101);
    let nested = SurfaceId(102);
    workspace.add_overlay(SurfaceId(99), Rect::new(0, 0, 1200, 800));
    workspace.set_modal(Some((modal, Rect::new(0, 0, 1200, 800))));
    workspace.add_modal_overlay(popup, modal, Rect::new(600, 400, 300, 200));
    workspace.add_modal_overlay(nested, modal, Rect::new(650, 450, 100, 100));
    let plan = workspace.scene_plan();
    assert_eq!(
        plan.hit_test(Point::new(675.0, 475.0)),
        Some(SceneTarget::Overlay(nested))
    );
    assert_eq!(
        plan.hit_test(Point::new(610.0, 410.0)),
        Some(SceneTarget::Overlay(popup))
    );
    assert_eq!(
        plan.hit_test(Point::new(300.0, 300.0)),
        Some(SceneTarget::Modal(modal))
    );
    workspace.remove_overlay(nested).unwrap();
    assert_eq!(
        workspace.scene_plan().hit_test(Point::new(675.0, 475.0)),
        Some(SceneTarget::Overlay(popup))
    );
    for replacement in [Some((SurfaceId(103), Rect::new(0, 0, 1200, 800))), None] {
        workspace.set_modal(replacement);
        assert!(
            !workspace
                .scene_plan()
                .entries()
                .iter()
                .any(|entry| entry.target == SceneTarget::Overlay(popup))
        );
    }
}

#[test]
fn rails_reserve_the_selected_edge_and_scene_uses_that_geometry() {
    use outpost_core::RailEdge;
    let mut workspace = Workspace::new(WorkspaceId(1), "Work", OUTPUT, 62);
    for size in [44, 56, 68] {
        for (edge, expected) in [
            (RailEdge::Left, Rect::new(size, 0, 1600 - size, 900)),
            (RailEdge::Right, Rect::new(0, 0, 1600 - size, 900)),
            (RailEdge::Top, Rect::new(0, size, 1600, 900 - size)),
            (RailEdge::Bottom, Rect::new(0, 0, 1600, 900 - size)),
        ] {
            workspace.set_rail(edge, size);
            assert_eq!(workspace.work_area(), expected);
            let scene = workspace.scene_plan();
            let rail = scene
                .entries()
                .iter()
                .find(|e| e.target == SceneTarget::Rail)
                .unwrap();
            assert_eq!(rail.geometry, workspace.rail_geometry());
            assert!(rail.accepts_pointer);
            assert_eq!(
                scene.hit_test(Point::new(
                    (rail.geometry.x + rail.geometry.width / 2) as f64,
                    (rail.geometry.y + rail.geometry.height / 2) as f64,
                )),
                Some(SceneTarget::Rail)
            );
            assert_eq!(RailEdge::parse(edge.label()), Some(edge));
            workspace.set_rail_width(0);
            assert_eq!(workspace.work_area(), OUTPUT);
            workspace.set_rail_width(size);
            assert_eq!(workspace.work_area(), expected);
        }
    }
}

#[test]
fn rail_preview_restores_stack_and_focus_and_click_commits_raise() {
    let mut w = Workspace::new(WorkspaceId(1), "Work", OUTPUT, 56);
    let rect = Rect::new(100, 100, 500, 400);
    w.map_window(WindowId(1), rect).unwrap();
    w.map_window(WindowId(2), rect).unwrap();
    w.set_floating_geometry(WindowId(1), rect).unwrap();
    w.set_floating_geometry(WindowId(2), rect).unwrap();
    let stack = w.stack().to_vec();
    let focus = w.focused();
    w.preview_window(Some(WindowId(1))).unwrap();
    assert_eq!(w.stack(), stack);
    assert_eq!(w.focused(), focus);
    assert_eq!(
        w.scene_plan().hit_test(Point::new(200.0, 200.0)),
        Some(SceneTarget::Client(WindowId(1)))
    );
    w.preview_window(None).unwrap();
    assert_eq!(
        w.scene_plan().hit_test(Point::new(200.0, 200.0)),
        Some(SceneTarget::Client(WindowId(2)))
    );
    w.preview_window(Some(WindowId(1))).unwrap();
    w.click_window(WindowId(1)).unwrap();
    w.preview_window(None).unwrap();
    assert_eq!(w.stack().last(), Some(&WindowId(1)));
    assert_eq!(w.focused(), Some(WindowId(1)));
}

#[test]
fn rail_preview_preserves_minimized_state_and_disappearing_targets() {
    let mut w = Workspace::new(WorkspaceId(1), "Work", OUTPUT, 56);
    w.map_window(WindowId(1), Rect::new(100, 100, 500, 400))
        .unwrap();
    w.set_minimized(WindowId(1), true).unwrap();
    w.preview_window(Some(WindowId(1))).unwrap();
    assert_eq!(w.is_minimized(WindowId(1)), Some(true));
    assert!(w.window_geometry(WindowId(1)).is_some());
    w.preview_window(None).unwrap();
    assert!(w.window_geometry(WindowId(1)).is_none());
    w.preview_window(Some(WindowId(1))).unwrap();
    w.unmap_window(WindowId(1)).unwrap();
    assert_eq!(w.previewed_window(), None);
    assert!(w.preview_window(Some(WindowId(99))).is_err());
}

#[test]
fn fullscreen_covers_the_output_and_restores_each_layout() {
    for mode in [LayoutMode::Floating, LayoutMode::Tiled] {
        let mut workspace = Workspace::new(WorkspaceId(1), "Work", OUTPUT, 72);
        workspace.set_layout_mode(mode);
        let first = WindowId(1);
        let second = WindowId(2);
        workspace
            .map_window(first, Rect::new(100, 80, 640, 480))
            .unwrap();
        workspace
            .map_window(second, Rect::new(180, 120, 400, 300))
            .unwrap();
        let before = workspace.window_geometry(first);
        workspace.set_fullscreen(first, true).unwrap();
        assert!(workspace.is_fullscreen(first));
        assert_eq!(workspace.window_geometry(first), Some(OUTPUT));
        assert_eq!(
            workspace.scene_plan().hit_test(Point::new(1.0, 1.0)),
            Some(SceneTarget::Client(first))
        );
        workspace.set_fullscreen(first, true).unwrap();
        workspace.set_fullscreen(first, false).unwrap();
        assert_eq!(workspace.window_geometry(first), before);
        assert_eq!(workspace.layout_mode(), mode);
    }
}

#[test]
fn fullscreen_tracks_output_and_preserves_maximized_restore() {
    let mut workspace = Workspace::new(WorkspaceId(1), "Work", OUTPUT, 72);
    workspace.set_layout_mode(LayoutMode::Floating);
    let id = WindowId(1);
    workspace
        .map_window(id, Rect::new(100, 80, 640, 480))
        .unwrap();
    let normal = workspace.window_geometry(id);
    workspace
        .set_floating_placement(id, FloatingPlacement::Maximized)
        .unwrap();
    workspace.set_fullscreen(id, true).unwrap();
    workspace.set_minimized(id, true).unwrap();
    assert_eq!(workspace.window_geometry(id), None);
    workspace.set_minimized(id, false).unwrap();
    let resized = Rect::new(0, 0, 1920, 1080);
    workspace.resize_output(resized);
    assert_eq!(workspace.window_geometry(id), Some(resized));
    workspace.set_fullscreen(id, false).unwrap();
    assert_eq!(workspace.window_geometry(id), Some(workspace.work_area()));
    workspace
        .set_floating_placement(id, FloatingPlacement::Normal)
        .unwrap();
    assert_eq!(workspace.window_geometry(id), normal);
    workspace.unmap_window(id).unwrap();
    assert!(!workspace.is_fullscreen(id));
    assert!(workspace.set_fullscreen(id, true).is_err());
}

#[test]
fn fullscreen_keeps_modal_input_above_the_entire_game() {
    let mut workspace = Workspace::new(WorkspaceId(1), "Work", OUTPUT, 72);
    let id = WindowId(1);
    workspace
        .map_window(id, Rect::new(100, 80, 640, 480))
        .unwrap();
    workspace.set_fullscreen(id, true).unwrap();
    workspace.set_modal(Some((SurfaceId(2), Rect::new(200, 200, 300, 200))));
    assert_eq!(
        workspace.scene_plan().hit_test(Point::new(1.0, 1.0)),
        Some(SceneTarget::Scrim)
    );
    assert_eq!(
        workspace.scene_plan().hit_test(Point::new(250.0, 250.0)),
        Some(SceneTarget::Modal(SurfaceId(2)))
    );
}

#[test]
fn modal_blocks_secondary_clients_and_tracks_monitor_changes() {
    let left = Rect::new(0, 0, 800, 600);
    let right = Rect::new(800, 0, 800, 600);
    let mut workspace = Workspace::new(WorkspaceId(1), "Work", left, 72);
    workspace.set_monitors(vec![("A".into(), left), ("B".into(), right)]);
    let client = WindowId(1);
    let point = Point::new(1000.0, 200.0);
    workspace
        .map_window(client, Rect::new(900, 100, 300, 250))
        .unwrap();
    assert_eq!(workspace.window_at(point), Some(client));

    let dialog = SurfaceId(2);
    workspace.set_modal(Some((dialog, Rect::new(200, 100, 300, 250))));
    let plan = workspace.scene_plan();
    assert_eq!(plan.hit_test(point), Some(SceneTarget::Scrim));
    assert_eq!(
        plan.hit_test(Point::new(250.0, 150.0)),
        Some(SceneTarget::Modal(dialog))
    );
    let rail = Point::new(10.0, 50.0);
    assert_eq!(plan.hit_test(rail), Some(SceneTarget::Rail));

    workspace.set_fullscreen(client, true).unwrap();
    assert_eq!(
        workspace.scene_plan().hit_test(point),
        Some(SceneTarget::Scrim)
    );
    assert_eq!(
        workspace.scene_plan().hit_test(rail),
        Some(SceneTarget::Rail)
    );
    workspace.set_fullscreen(client, false).unwrap();

    let portrait = Rect::new(800, 0, 600, 1000);
    workspace.set_monitors(vec![("A".into(), left), ("B".into(), portrait)]);
    assert_eq!(
        workspace.scene_plan().hit_test(Point::new(900.0, 950.0)),
        Some(SceneTarget::Scrim)
    );
    assert_eq!(
        workspace.scene_plan().hit_test(Point::new(500.0, 950.0)),
        None
    );
    workspace.set_monitors(vec![("A".into(), left)]);
    assert_eq!(workspace.scene_plan().hit_test(point), None);
}
