use crate::{Point, Rect, SurfaceId, WindowId, Workspace};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SceneTarget {
    Wallpaper,
    Rail,
    EmptyState,
    Client(WindowId),
    Popup { surface: SurfaceId, owner: WindowId },
    Overlay(SurfaceId),
    Scrim,
    Modal(SurfaceId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SceneEntry {
    pub target: SceneTarget,
    pub geometry: Rect,
    pub accepts_pointer: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenePlan {
    entries: Vec<SceneEntry>,
}

impl ScenePlan {
    pub fn entries(&self) -> &[SceneEntry] {
        &self.entries
    }

    pub fn hit_test(&self, point: Point) -> Option<SceneTarget> {
        self.entries.iter().rev().find_map(|entry| {
            (entry.accepts_pointer && entry.geometry.contains(point)).then_some(entry.target)
        })
    }
}

impl Workspace {
    pub fn scene_plan(&self) -> ScenePlan {
        let mut entries = vec![
            SceneEntry {
                target: SceneTarget::Wallpaper,
                geometry: self.output(),
                accepts_pointer: false,
            },
            SceneEntry {
                target: SceneTarget::Rail,
                geometry: self.rail_geometry(),
                accepts_pointer: true,
            },
        ];
        let geometries = self.window_geometries();
        if !self.has_visible_windows() {
            entries.push(SceneEntry {
                target: SceneTarget::EmptyState,
                geometry: self.work_area(),
                accepts_pointer: true,
            });
        } else {
            entries.extend(self.stack().iter().filter_map(|window| {
                geometries.get(window).copied().map(|geometry| SceneEntry {
                    target: SceneTarget::Client(*window),
                    geometry,
                    accepts_pointer: true,
                })
            }));
        }
        if let Some(id) = self.previewed_window()
            && let Some(index) = entries
                .iter()
                .position(|entry| entry.target == SceneTarget::Client(id))
        {
            let entry = entries.remove(index);
            entries.push(entry);
        }
        entries.extend(
            self.popups()
                .iter()
                .filter(|(_, owner, _)| geometries.contains_key(owner))
                .map(|(surface, owner, geometry)| SceneEntry {
                    target: SceneTarget::Popup {
                        surface: *surface,
                        owner: *owner,
                    },
                    geometry: *geometry,
                    accepts_pointer: true,
                }),
        );
        entries.extend(
            self.overlays()
                .iter()
                .filter(|(surface, _)| self.overlay_modal_owner(*surface).is_none())
                .map(|(surface, geometry)| SceneEntry {
                    target: SceneTarget::Overlay(*surface),
                    geometry: *geometry,
                    accepts_pointer: true,
                }),
        );
        if let Some((surface, geometry)) = self.modal() {
            entries.push(SceneEntry {
                target: SceneTarget::Scrim,
                geometry: if self
                    .stack()
                    .iter()
                    .any(|id| self.is_fullscreen(*id) && self.is_minimized(*id) == Some(false))
                {
                    self.output()
                } else {
                    self.work_area()
                },
                accepts_pointer: true,
            });
            entries.push(SceneEntry {
                target: SceneTarget::Modal(surface),
                geometry,
                accepts_pointer: true,
            });
        }
        if let Some((modal, _)) = self.modal() {
            entries.extend(self.overlays().iter().filter_map(|(surface, geometry)| {
                (self.overlay_modal_owner(*surface) == Some(modal)).then_some(SceneEntry {
                    target: SceneTarget::Overlay(*surface),
                    geometry: *geometry,
                    accepts_pointer: true,
                })
            }));
        }
        ScenePlan { entries }
    }
}
