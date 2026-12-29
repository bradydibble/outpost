"""Critical create/edit/copy/paste/save/close/reopen document journey."""
BACKEND = "system-session"


def test_document_roundtrip(desktop, report):
    desktop.login()
    desktop.document_roundtrip()
    report['checks'].append('Editor clipboard and disk save/reopen roundtrip through real input')
    desktop.logout()
