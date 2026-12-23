"""Six requests at once must all be answered, as a browser sends them. / Шесть запросов сразу, как шлёт браузер, должны получить ответ."""
import socket,subprocess,os,time,threading,sys
exe=sys.argv[1]; bad=0; N=60
for k in range(N):
    a=subprocess.Popen([exe,'ui','--no-open'],env=dict(os.environ,LOCALAPPDATA='/tmp/geoshift-panel',XDG_DATA_HOME='/tmp/geoshift-panel'),stdout=subprocess.DEVNULL)
    for _ in range(50):
        try: socket.create_connection(('127.0.0.1',47800),1).close(); break
        except OSError: time.sleep(.02)
    res=[]
    socks=[]
    def go(p):
        s=socket.create_connection(('127.0.0.1',47800)); socks.append(s); s.settimeout(3)
        s.sendall(f'GET {p} HTTP/1.1\r\nHost: 127.0.0.1:47800\r\n\r\n'.encode())
        try: res.append(len(s.recv(10)))
        except Exception as e: res.append(p)
    t=[threading.Thread(target=go,args=(p,)) for p in ('/','/app.js','/style.css','/i18n.js','/leaflet.js','/leaflet.css')]
    [x.start() for x in t]; [x.join() for x in t]
    if any(isinstance(r,str) for r in res): bad+=1
    a.kill(); a.wait(); [s.close() for s in socks]
print('stuck in',bad,'of',N,'starts'); sys.exit(bool(bad))
