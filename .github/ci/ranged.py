"""ranged.py <artifact id> <conns> <out|-stream>: read an artifact by ranges; stream unpacks each member as it arrives."""
import sys,os,io,time,subprocess,zipfile,urllib.request,struct
from concurrent.futures import ThreadPoolExecutor
aid,conns,mode=sys.argv[1],int(sys.argv[2]),sys.argv[3]
url=subprocess.run(['curl','-s','-o','/dev/null','-w','%{redirect_url}','-H','Authorization: Bearer '+os.environ['GH_TOKEN'],f"https://api.github.com/repos/{os.environ['GITHUB_REPOSITORY']}/actions/artifacts/{aid}/zip"],capture_output=True,text=True,check=True).stdout
def get(a,b):
    with urllib.request.urlopen(urllib.request.Request(url,headers={'Range':f'bytes={a}-{b}'})) as r: return r.read(), r.headers
_,h=get(0,0); size=int(h['Content-Range'].split('/')[1]); step=16<<20
class F(io.RawIOBase):
    p=0
    def seekable(s): return True
    def readable(s): return True
    def seek(s,o,w=0): s.p=o if w==0 else s.p+o if w==1 else size+o; return s.p
    def tell(s): return s.p
    def read(s,n=-1):
        n=size-s.p if n<0 else min(n,size-s.p)
        if n<=0:return b''
        d,_=get(s.p,s.p+n-1); s.p+=n; return d
t=time.time()
if mode=='raw':
    with ThreadPoolExecutor(conns) as p: n=sum(p.map(lambda a:len(get(a,min(size,a+step)-1)[0]),range(0,size,step)))
    print(f'ranges x{conns}, memory only: {n/1e6:.0f} MB in {time.time()-t:.1f} s',flush=True); sys.exit()
z=zipfile.ZipFile(io.BufferedReader(F(),1<<20))
for i in z.infolist():
    if not i.filename.endswith('.zst'): continue
    head,_=get(i.header_offset,i.header_offset+29); a=i.header_offset+30+sum(struct.unpack('<HH',head[26:30])); e=a+i.file_size
    dest=os.path.expanduser('~/.cargo') if 'crates' in i.filename else '.'
    sh=subprocess.Popen(['bash','-c',f'zstd -dc -T0 | tar -x -C {dest}'],stdin=subprocess.PIPE)
    with ThreadPoolExecutor(conns) as p:
        from collections import deque
        q=deque(); it=iter(range(a,e,step)); 
        for x in it:
            q.append(p.submit(get,x,min(e,x+step)-1))
            if len(q)>=conns*2: sh.stdin.write(q.popleft().result()[0])
        while q: sh.stdin.write(q.popleft().result()[0])
    sh.stdin.close(); sh.wait(); print(f'{i.filename}: {i.file_size/1e6:.0f} MB streamed and unpacked by {time.time()-t:.1f} s',flush=True)
