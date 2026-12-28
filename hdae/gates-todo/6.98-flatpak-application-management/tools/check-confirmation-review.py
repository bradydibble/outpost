import os, selectors, subprocess, time

def inventory():
    return subprocess.check_output(['flatpak', 'list', '--user', '--app', '--columns=ref'], text=True).splitlines()

def reject(args, expected):
    p = subprocess.Popen(['/usr/local/bin/outpost-flatpak'] + args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    selector = selectors.DefaultSelector()
    selector.register(p.stdout, selectors.EVENT_READ)
    pending = b''
    consent = False
    done = False
    deadline = time.monotonic() + 60
    try:
        while time.monotonic() < deadline and not done:
            for key, _ in selector.select(1):
                chunk = os.read(key.fileobj.fileno(), 65536)
                if not chunk:
                    done = True
                    break
                pending += chunk
                while b'\n' in pending:
                    line, pending = pending.split(b'\n', 1)
                    fields = [bytes.fromhex(v.decode()).decode() for v in line.split(b'\t')[1:]]
                    if fields[0] == 'consent':
                        assert expected in fields[1], fields[1]
                        assert '\n\nDetails\n' in fields[1]
                        print(args[0] + ': ' + fields[1].split('\n\nDetails\n')[0], flush=True)
                        p.stdin.write(b'reject\n')
                        p.stdin.flush()
                        consent = True
                    elif fields[0] == 'done':
                        done = True
        assert consent and done, 'No completed consent/rejection within timeout'
        p.wait(timeout=5)
    finally:
        if p.poll() is None:
            p.kill()
        p.wait()
        selector.close()

before = inventory()
assert before, 'Expected an installed application for non-mutating removal review'
reference = before[0]
if not reference.startswith('app/'):
    reference = 'app/' + reference
reject(['remove', 'user', reference], 'saved data will be kept')
reject(['install', 'user', 'flathub', 'app/org.gnome.Calculator/aarch64/stable'], 'Download:')
assert inventory() == before, 'Inventory changed despite rejecting transactions'
print('Both confirmations rejected; installed application inventory unchanged.')
