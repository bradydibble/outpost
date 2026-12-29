"""Workspace creation regression: all profiles, cancellation and invalid shares.

Uses the existing real-input Workspace journeys; no control-socket shortcuts.
"""
BACKEND = "system-session"


def test_workspace_profiles_and_recovery(desktop, report):
    desktop.login()
    desktop.journeys(report)
    desktop.logout()
