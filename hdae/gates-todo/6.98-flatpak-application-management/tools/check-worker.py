#!/usr/bin/env python3
"""Disposable Linux VM: native worker lifecycle against a signed local fixture."""
import os, selectors, subprocess as sp, sys, tempfile, time
from pathlib import Path
worker=str(Path(sys.argv[1]).resolve())
fixture=Path(sys.argv[2]).resolve()
with tempfile.TemporaryDirectory(prefix='outpost-worker-') as directory:
 env=dict(os.environ,FLATPAK_USER_DIR=directory)
 Path(directory,'.outpost-sources-initialized').write_text('1\n')
 sp.run(['flatpak','remote-add','--user',f'--gpg-import={fixture}/public.gpg','proof',str(fixture/'repo')],env=env,check=True)
 def run(args,accept=True,expect=0,cancel=False):
  p=sp.Popen([worker]+args,env=env,stdin=sp.PIPE,stdout=sp.PIPE,text=True)
  poll=selectors.DefaultSelector();poll.register(p.stdout,selectors.EVENT_READ);events=[];until=time.monotonic()+90
  try:
   while time.monotonic()<until:
    if not poll.select(1):continue
    line=p.stdout.readline()
    if not line:break
    f=[bytes.fromhex(x).decode() for x in line.rstrip('\n').split('\t')[1:]];events.append(f)
    if f[0]=='consent':p.stdin.write('cancel\n' if cancel else ('accept\n' if accept else 'reject\n'));p.stdin.flush()
   else:raise AssertionError('worker timeout')
   p.wait(timeout=5);assert p.returncode==expect,(args,p.returncode,events)
   assert (events[-1][0]=='done')==(expect==0),(args,events)
   print('PASS',args,'rejected' if not accept else 'cancelled' if cancel else '',flush=True)
   return events
  finally:
   if p.poll() is None:p.kill();p.wait()
   p.stdin.close();p.stdout.close();poll.close()
 ref='app/org.outpost.Proof/aarch64/stable'
 assert not [x for x in run(['installed','user']) if x[0]=='app']
 run(['install','user','proof',ref],accept=False,expect=1)
 assert not [x for x in run(['installed','user']) if x[0]=='app']
 run(['install','user','proof',ref],cancel=True,expect=1)
 run(['install','user','proof',ref])
 assert any(x[0]=='app' and x[2]==ref for x in run(['installed','user']))
 sp.run(['sh',str(Path(__file__).parent/'build-fixture.sh'),str(fixture),'v2'],check=True,stdout=sp.DEVNULL,stderr=sp.DEVNULL)
 assert any(x[0]=='app' and x[2]==ref for x in run(['updates','user']))
 run(['update','user',ref])
 assert not [x for x in run(['updates','user']) if x[0]=='app']
 run(['remove','user',ref])
 assert not [x for x in run(['installed','user']) if x[0]=='app']
 run(['install','user','proof','app/../../bad'],expect=1)
 print('PASS signed install/reject/cancel/update/remove and inventory reconciliation')
