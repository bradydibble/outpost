import json,socket
from pathlib import Path
root=Path(__file__).resolve().parent
config=json.loads((root/'config.json').read_text())
with socket.socket() as server:
 server.bind(('0.0.0.0',0));server.listen()
 (root/'port').write_text(str(server.getsockname()[1]))
 server.settimeout(900)
 while True:
  connection,_=server.accept()
  with connection: connection.sendall(config['token'].encode())
