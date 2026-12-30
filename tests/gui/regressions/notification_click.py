"""Regression: a click on a notification must not reach the panel behind it."""
import time

BACKEND = "system-session"
FRAME = 'Outpost Global Settings'


def test_notification_above_settings_takes_the_click(desktop, report):
    desktop.login()
    desktop.overview()
    desktop.press('Outpost Overview', 'Settings')
    # Settings covers the whole display, so its control bounds are display positions.
    _, close = desktop.wait(lambda: desktop.control(FRAME, 'Close settings', 'button'), 'Settings opened')
    x, y, width, height = close['bounds']
    close = (x + width / 2, y + height / 2)
    assert 962 < close[0] < 1220 and 14 < close[1] < 82, 'Notifications no longer cover Close settings'
    # Fixture: an application sends a notification, which appears at the top right.
    desktop.guest(f'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{desktop.user_uid}/bus '
                  'busctl --user call org.freedesktop.Notifications /org/freedesktop/Notifications '
                  "org.freedesktop.Notifications Notify 'susssasa{sv}i' fixture 0 '' 'Test' 'Above Settings' 0 0 0")
    time.sleep(.7)
    desktop.capture('notification')
    desktop.click(*close)
    time.sleep(.7)
    desktop.capture('notification-clicked')
    assert desktop.control(FRAME, 'Close settings', 'button'), 'A click on the notification closed Settings'
    # The first click pinned the notification. Its own close button removes it.
    desktop.click(1246, 34)
    time.sleep(.7)
    assert desktop.control(FRAME, 'Close settings', 'button'), 'Closing the notification closed Settings'
    # The same position now belongs to Settings again.
    desktop.click(*close)
    desktop.wait(lambda: not desktop.control(FRAME, 'Close settings', 'button'), 'Settings closed')
    desktop.logout()
    report['checks'].append('A click on a notification above Settings reached the notification only')
