"""Protect opening Applications and launching Editor through real GUI input.

Requires: headless compositor test build, GTK AT-SPI, installed Outpost apps.
This is the first feasibility example; the full case runner follows Stop A.
"""


def test_launch_editor(desktop):
    desktop.press('CTRL+1')
    desktop.wait_for_button('Applications').click()
    desktop.wait_for_button('Editor').click()
    desktop.expect_window('Outpost Editor')
