import json,os,socket,sys,threading,tty
tty.setraw(0)
sessions=os.path.join(os.path.dirname(sys.argv[0]),'sessions')
os.makedirs(sessions,exist_ok=True)
path=sys.argv[sys.argv.index('--messaging-socket-path')+1]
server=socket.socket(socket.AF_UNIX);server.bind(path);server.listen()
json.dump({'sessionId':'00000000-0000-4000-8000-000000000006','pid':os.getpid(),'messagingSocketPath':path,'peerProtocol':1},open(sessions+'/%d.json'%os.getpid(),'w'))
json.dump({'peerToken':'peer-token'},open(sessions+'/%d.abc.key'%os.getpid(),'w'))
noted=threading.Event()
def drain():
 while True:
  conn,_=server.accept()
  while conn.recv(65536):noted.set()
  conn.close()
threading.Thread(target=drain,daemon=True).start()
print(']0;✳ Claude Code',end='',flush=True)
