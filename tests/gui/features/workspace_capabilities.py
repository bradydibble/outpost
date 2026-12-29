"""Capabilities change actual application behavior, with an enabled control."""
BACKEND = 'system-session'


def test_enabled_and_root_blocked(desktop, report):
    desktop.login()
    desktop.capability_journey([], report)
    desktop.capability_journey(['root'], report)
    desktop.logout()


def test_device_and_document_mount_denials(desktop, report):
    desktop.login()
    desktop.capability_journey(['camera', 'microphone', 'usb', 'fuse'], report)
    desktop.logout()


def test_account_write_denied(desktop, report):
    desktop.login()
    desktop.capability_journey(['accounts'], report)
    desktop.logout()


def test_system_software_write_denied(desktop, report):
    desktop.login()
    desktop.capability_journey(['packages'], report)
    desktop.logout()


def test_system_configuration_write_denied(desktop, report):
    desktop.login()
    desktop.capability_journey(['configuration'], report)
    desktop.logout()


def test_network_connection_denied(desktop, report):
    desktop.login()
    desktop.capability_journey(['network'], report)
    desktop.logout()
