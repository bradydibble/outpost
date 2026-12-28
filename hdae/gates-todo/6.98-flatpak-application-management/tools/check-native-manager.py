import os, tempfile, subprocess as sp, time, socket, threading
from pathlib import Path
root=Path('/home/outpost')
runtime=Path(tempfile.mkdtemp(prefix='outpost-manager-ui-'));os.chmod(runtime,0o700)
os.environ.update(XDG_RUNTIME_DIR=str(runtime),WAYLAND_DISPLAY='manager-test',GTK_A11Y='atspi',GDK_BACKEND='wayland',GSK_RENDERER='cairo',PATH=str(root/'crates/outpost-flatpak/target/debug')+':'+os.environ['PATH'])
a11y=sp.Popen(['/usr/libexec/at-spi-bus-launcher','--launch-immediately'],stdout=open('/tmp/manager-a11y.log','w'),stderr=sp.STDOUT)
time.sleep(2)
address=sp.check_output(['gdbus','call','--session','--dest','org.a11y.Bus','--object-path','/org/a11y/bus','--method','org.a11y.Bus.GetAddress'],text=True).split("'")[1]
registry=sp.Popen(['/usr/libexec/at-spi2-registryd'],env=dict(os.environ,AT_SPI_BUS_ADDRESS=address),stdout=open('/tmp/manager-registry.log','w'),stderr=sp.STDOUT)
time.sleep(1)
commands=[]
sock=socket.socket(socket.AF_UNIX);sock.bind(str(runtime/'outpost-shell-v1.sock'));sock.listen()
def serve():
 while True:
  c,_=sock.accept();data=b''
  while True:
   p=c.recv(4096)
   if not p:break
   data+=p
  commands.append(data.decode());c.sendall(b'ok\n');c.close()
threading.Thread(target=serve,daemon=True).start()
weston=sp.Popen(['weston','--backend=headless-backend.so','--socket=manager-test','--width=1400','--height=1000','--idle-time=0'],stdout=open('/tmp/manager-weston.log','w'),stderr=sp.STDOUT)
time.sleep(2)
shell=sp.Popen([str(root/'crates/outpost-shell/target/debug/outpost-shell'),'1'],stdout=open('/tmp/manager-shell.log','w'),stderr=sp.STDOUT)
try:
 import pyatspi
 desktop=pyatspi.Registry.getDesktop(0)
 def nodes(n,depth=0):
  if depth>40:return
  yield n
  try:
   for child in n:yield from nodes(child,depth+1)
  except Exception:pass
 def find(name,role=None,timeout=15):
  end=time.monotonic()+timeout
  while time.monotonic()<end:
   for n in nodes(desktop):
    if n.name==name and (role is None or n.getRoleName()==role):return n
   time.sleep(.2)
  print([(n.getRoleName(),n.name[:120]) for n in nodes(desktop) if n.getRoleName() in ['text','entry','search box']],flush=True)
  raise AssertionError('Missing '+name)
 def click(name,role=None):
  n=find(name,role);assert n.queryAction().doAction(0);time.sleep(.6)
 click('Applications','button')
 click('Install and manage applications','button')
 find('Text Editor')
 print('PASS native installed inventory',flush=True)
 click('Remove','button');click('Cancel','button');click('Refresh','button');find('Text Editor')
 print('PASS native removal cancellation',flush=True)
 marker=Path.home()/'.var/app/org.gnome.TextEditor/data/outpost-retention-test';marker.parent.mkdir(parents=True,exist_ok=True);marker.write_text('keep me')
 click('Remove','button');click('Confirm','button');time.sleep(2)
 assert marker.read_text()=='keep me'
 click('Discover','button')
 search=next(n for n in nodes(desktop) if n.getRoleName() in ['text','entry'] and n.getState().contains(pyatspi.STATE_EDITABLE));search.queryEditableText().setTextContents('org.gnome.TextEditor');time.sleep(2)
 find('Text Editor');click('Install','button');click('Confirm','button');find('Open','button',timeout=90)
 print('PASS native install/remove/confirmation/progress reconciliation',flush=True)
 click('Sources','button');find('flathub · user\nhttps://dl.flathub.org/repo/')
 print('PASS native sources',flush=True)
 click('Discover','button')
 search=next(n for n in nodes(desktop) if n.getRoleName() in ['text','entry'] and n.getState().contains(pyatspi.STATE_EDITABLE));search.queryEditableText().setTextContents('org.gnome.TextEditor');time.sleep(2)
 find('Text Editor');click('Open','button')
 assert any(c.startswith('v1 launch-flatpak 1 user app/org.gnome.TextEditor/aarch64/stable') for c in commands),commands
 print('PASS native search and typed Workspace launch intent',flush=True)
finally:
 shell.terminate();shell.wait(timeout=5);weston.terminate();weston.wait(timeout=5);registry.terminate();registry.wait(timeout=5);a11y.terminate();a11y.wait(timeout=5)
