import os, socket, subprocess as sp, signal, time, array
from pathlib import Path
assert os.geteuid()==0
root=Path('/opt/outpost-flatpak-proof');root.mkdir(exist_ok=True)
def user():os.setgroups([]);os.setresgid(1000,1000,1000);os.setresuid(1000,1000,1000)
def credentials():os.setgroups([1000]);os.setresgid(1000,0,0);os.setresuid(1000,0,0)
# Read descendants through the initial thread's children list.
def descendants(pid):
 result=[];pending=[pid]
 while pending:
  parent=pending.pop()
  try:children=[int(x) for x in Path(f'/proc/{parent}/task/{parent}/children').read_text().split()]
  except FileNotFoundError:children=[]
  result.extend(children);pending.extend(children)
 return result
base=dict(os.environ,HOME='/home/outpost',XDG_RUNTIME_DIR='/run/user/1000',OUTPOST_WAYLAND_DISPLAY='typed-test')
base.pop('FLATPAK_USER_DIR',None);base.pop('XDG_DATA_HOME',None)
weston=sp.Popen(['weston','--backend=headless-backend.so','--socket=typed-test','--idle-time=0'],env=base,preexec_fn=user,stdout=open('/tmp/typed-weston.log','w'),stderr=sp.STDOUT)
try:
 time.sleep(2)
 for profile in ['sandboxed','ephemeral']:
  control,child_control=socket.socketpair(socket.AF_UNIX,socket.SOCK_DGRAM);ready,child_ready=socket.socketpair()
  env=dict(base,OUTPOST_WORKSPACE_CONTROL_FD=str(child_control.fileno()),OUTPOST_WORKSPACE_READY_FD=str(child_ready.fileno()),OUTPOST_TEST_WORKSPACE_SUPERVISOR=str(root/'supervisor'),OUTPOST_WORKSPACE_POLICY=f'version=3\nworkspace=46\nprofile={profile}\nroot=blocked\nnetwork=disabled\ndisabled-capabilities=none\n')
  p=sp.Popen([str(root/'launcher')],env=env,preexec_fn=credentials,pass_fds=(child_control.fileno(),child_ready.fileno()),stdout=open('/tmp/typed-supervisor.log','w'),stderr=sp.STDOUT,start_new_session=True)
  child_control.close();child_ready.close()
  try:
   ready.settimeout(20);ack=ready.recv(1024);assert ack,Path('/tmp/typed-supervisor.log').read_text()
   display=socket.socket(socket.AF_UNIX);display.connect('/run/user/1000/typed-test')
   control.sendmsg([b'v2 launch-flatpak user app/org.gnome.TextEditor/aarch64/stable 100 dark'],[(socket.SOL_SOCKET,socket.SCM_RIGHTS,array.array('i',[display.fileno()]))]);display.close()
   deadline=time.monotonic()+20;found=[]
   while time.monotonic()<deadline:
    for pid in descendants(p.pid):
     try:
      if Path(f'/proc/{pid}/comm').read_text().startswith('gnome-text-edit'):
       status=Path(f'/proc/{pid}/status').read_text();assert 'NoNewPrivs:\t1' in status and 'CapEff:\t0000000000000000' in status;found.append(pid)
     except FileNotFoundError:pass
    if found:break
    time.sleep(.3)
   time.sleep(2)
   assert found and all(Path(f'/proc/{pid}').exists() for pid in found),(profile,Path('/tmp/typed-supervisor.log').read_text())
   print('PASS typed launch',profile,'editor under supervisor, NNP1, CapEff0',flush=True)
   children=descendants(p.pid);control.send(b'v2 shutdown');p.wait(timeout=10)
   time.sleep(.5);assert not any(Path(f'/proc/{pid}').exists() for pid in children)
   print('PASS typed launch teardown',profile,flush=True)
  finally:
   if p.poll() is None:os.killpg(p.pid,signal.SIGKILL);p.wait()
   control.close();ready.close()
finally:weston.terminate();weston.wait(timeout=5)
