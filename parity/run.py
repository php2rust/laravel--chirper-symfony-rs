"""Send the same requests to the PHP original and the Rust port, and compare every result.

usage: run.py PHP_DATABASE RUST_DATABASE

The original runs on port 8001 and the port on 8002. Laravel must have made both
databases (`php artisan migrate`). The script deletes the rows in both.
"""
import html.parser, json, re, sqlite3, sys, time, requests
A=('php','http://localhost:8001',sys.argv[1]); B=('rust','http://localhost:8002',sys.argv[2])
VOID=set('area base br col embed hr img input link meta source track wbr path stop'.split())
class P(html.parser.HTMLParser):
    def __init__(s): super().__init__(convert_charrefs=True); s.o=[]
    def handle_starttag(s,t,a):
        a=dict(a)
        if t=='script' or (t=='link' and '/build/' in (a.get('href')or'')): return
        s.o.append((t,tuple(sorted((k,re.sub(r'\s+',' ',v or '').strip() if k=='class' else v) for k,v in a.items()))))
    handle_startendtag=handle_starttag
    def handle_endtag(s,t):
        if t not in VOID and t!='script': s.o.append('/'+t)
    def handle_data(s,d):
        inside=s.o and isinstance(s.o[-1],tuple) and s.o[-1][0]=='textarea'
        d=d if inside else re.sub(r'\s+',' ',d).strip()
        if d: s.o.append(d)
def dom(t,base):
    t=re.sub(r'<script.*?</script>','',t,flags=re.S)
    t=t.replace(base,'BASE'); t=re.sub(r'(name="_token" value=")[^"]+"( autocomplete="off")?',r'\1T"',t)
    t=re.sub(r'\b\d+ seconds? ago|just now','N seconds ago',t)
    p=P(); p.feed(t); return p.o
class S:
    def __init__(s,side): s.name,s.base,s.db=side; s.r=requests.Session(); s.ref='/'
    def token(s):
        t=s.r.get(s.base+'/login',allow_redirects=False).text
        m=re.search(r'name="_token" value="([^"]+)"',t)
        if not m: m=re.search(r'name="_token" value="([^"]+)"',s.r.get(s.base+'/').text)
        return m[1]
    def do(s,m,path,data=None,csrf=True,headers=None,ref=None):
        h={'Referer':s.base+(ref or '/')}; h.update(headers or {})
        d=None
        if m!='GET' and m!='HEAD':
            d=list((data or {}).items()) if not isinstance(data,list) else list(data)
            if csrf: d=[('_token',s.token())]+d
        r=s.r.request(m,s.base+path,data=d,headers=h,allow_redirects=False)
        out={'status':r.status_code}
        if 'location' in r.headers:
            out['location']=r.headers['location'].replace(s.base,'') or '/'
            f=s.r.get(s.base+out['location'],allow_redirects=False)
            out['after']=(f.status_code,dom(f.text,s.base) if f.status_code==200 else f.headers.get('location','').replace(s.base,''))
        elif 'json' in r.headers.get('content-type',''): out['json']=r.json()
        elif r.status_code==200: out['page']=dom(r.text,s.base)
        elif r.status_code>=400: out['title']=(re.findall(r'<title>\s*(.*?)\s*</title>',r.text,re.S) or [''])[0]
        return out
def rows(db):
    c=sqlite3.connect(db); return {'users':c.execute('select id,name,email,email_verified_at from users order by id').fetchall(),'chirps':c.execute('select id,user_id,message from chirps order by id').fetchall()}
res=[]
# Differences that we know, understand and list in the notes.
KNOWN=[(r'title|status|json',r"(edit id (1\.0|%201))",'PHP lets SQLite convert the text to a number'),(r'page',r'edit id (1\.0|%201)','same'),
 (r'title',r'(guest GET /(chirps|logout)|update PATCH)','error page wording'),(r'json',r'json 404','error wording'),
 (r'after',r'register array (name|email)|chirp array','PHP answers 500')]
def known(n,k): return next((w for a,b,w in KNOWN if re.fullmatch(a,k) and re.match(b,n)),None)
def sync():
    ca,cb=sqlite3.connect(A[2]),sqlite3.connect(B[2]); top={}
    for t,cols in (('users','id,email'),('chirps','id,message')):
        x,y=[set(c.execute(f'select {cols} from {t}')) for c in (ca,cb)]
        for c,o in ((ca,x-y),(cb,y-x)):
            for r in o: c.execute(f'delete from {t} where id=?',(r[0],))
            m=c.execute(f'select max(id) from {t}').fetchone()[0] or 0; c.execute('update sqlite_sequence set seq=? where name=?',(m,t))
    ca.commit(); cb.commit()
def diff(a,b):
    d=[]
    for k in sorted(set(a)|set(b)):
        if a.get(k)!=b.get(k):
            x,y=a.get(k),b.get(k)
            if k=='after' and x and y and isinstance(x[1],list) and isinstance(y[1],list): x,y=x[1],y[1]
            if isinstance(x,list) and isinstance(y,list):
                i=next((i for i,(p,q) in enumerate(zip(x,y)) if p!=q),min(len(x),len(y))); x,y=x[i:i+3],y[i:i+3]
            d.append((k,x,y))
    return d
def spread():
    # The two requests can fall in different seconds. Give each chirp its own time, equal in both
    # databases, so that a tie in the sort order cannot differ. `parity/ties.py` tests ties.
    for db in (A[2],B[2]):
        c=sqlite3.connect(db); c.execute("update chirps set created_at=datetime(strftime('%s','now')-5400+id,'unixepoch'), updated_at=datetime(strftime('%s','now')-5400+id,'unixepoch')"); c.commit()
def step(name,m,path,data=None,pair=None,**k):
    spread(); p=pair; a=p[0].do(m,path,data,**k); b=p[1].do(m,path,data,**k)
    d=diff(a,b); ra,rb=rows(A[2]),rows(B[2])
    for t in ra:
        if ra[t]!=rb[t]: d.append(('db '+t,ra[t][-2:],rb[t][-2:]))
    if any(x[0].startswith('db') for x in d): sync()
    bad=[x for x in d if not known(name,x[0])]; kind='SAME ' if not d else 'NEW  ' if bad else 'KNOWN'
    res.append((name,a['status'],b['status'],d,kind)); print(kind,name[:70],a['status'],b['status'],'; '.join(sorted({known(name,x[0]) or '' for x in d}))); d=bad
    for x in d: print('    ',x[0],'\n       php :',str(x[1])[:330],'\n       rust:',str(x[2])[:330])
def new(): return S(A),S(B)
for f in (A[2],B[2]):
    c=sqlite3.connect(f)
    for t in 'chirps users sessions cache'.split(): c.execute(f'delete from {t}')
    c.execute("delete from sqlite_sequence where name in ('users','chirps')"); c.commit()
g=new()
for p in ['/','/login','/register','/chirps/1/edit','/nope','/chirps','/logout','/robots.txt']: step('guest GET '+p,'GET',p,pair=g)
step('guest HEAD /','HEAD','/',pair=g)
for m,p in [('POST','/chirps'),('PUT','/chirps/1'),('DELETE','/chirps/1'),('POST','/logout')]: step(f'guest {m} {p}',m,p,{'message':'x'},pair=g)
R={'name':'Ann','email':'ann@example.com','password':'password1','password_confirmation':'password1'}
def reg(n,pair=None,**o): d={**R,**o}; d={k:v for k,v in d.items() if v is not None}; step('register '+n,'POST','/register',d,pair=pair or new(),ref='/register')
reg('empty',name='',email='',password='',password_confirmation=''); reg('missing fields',name=None,email=None,password=None,password_confirmation=None)
reg('short password',password='short',password_confirmation='short'); reg('mismatch',password_confirmation='other')
reg('no confirmation',password_confirmation=None); reg('short+mismatch',password='abc',password_confirmation='x')
for e in ['plain','a@b','a b@example.com','a@example.com.','.a@example.com','a..b@example.com','"q q"@example.com','a@-x.com','ü@example.com','a@exämple.com','a@[127.0.0.1]','a@example.com\nx','<x>@example.com',"o'neil@example",'a@b@c.com','a'*65+'@example.com','a@'+'b'*64+'.com','x'*60+'@'+('y'*60+'.')*3+'com', 'x'*60+'@'+('y'*60+'.')*4+'com']:
    reg('email '+repr(e)[:50],name='E',email=e,password='bad',password_confirmation='bad')
reg('name 256',name='n'*256); reg('name spaces',name='   ')
reg('password 73 bytes',password='p'*73,password_confirmation='p'*73,email='long@example.com')
reg('array name',**{'name':None,'name[]':'x'}); reg('array email',**{'email':None,'email[]':'x'}); reg('array password',**{'password':None,'password[]':'x'})
if sys.argv[-1]=='--reset-long':
    pass
a1=new(); reg('ok',pair=a1); step('signed-in home','GET','/',pair=a1); step('signed-in /login','GET','/login',pair=a1); step('signed-in POST /register','POST','/register',R,pair=a1)
reg('duplicate'); reg('duplicate other case',email='ANN@example.com',name='Ann Caps')
reg('html name, spaces round email',name='  <b>Bob</b> & "Co" ',email='  bob@example.com ')
reg('unicode name 255',name='é'*255,email='uni@example.com')
reg('password with outer spaces',email='sp@example.com',password='  pass word  ',password_confirmation='  pass word  ')
def ch(n,msg,pair=a1): step('chirp '+n,'POST','/chirps',msg if isinstance(msg,(list,dict)) else {'message':msg},pair=pair)
ch('ok','Hello world'); ch('empty',''); ch('missing',{}); ch('spaces','   '); ch('255','x'*255); ch('256','x'*256); ch('emoji 255','😀'*255); ch('emoji 256','😀'*256)
ch('html','<script>alert(1)</script> & "q" \'s\' `b`'); ch('crlf','a\r\nb\r\n\r\nc'); ch('255 with crlf','a\r\n'*85); ch('trim','  \t x \n '); ch('nbsp',' x '); ch('zero width','​x​'); ch('ideographic space','　x　'); ch('only zero width','​'); ch('zero','0'); ch('array',[('message[]','x')]); ch('nul','a\0b'); ch('jinja','{{ 7*7 }} {% if %}'); ch('extra field',{'message':'mass','user_id':'2','id':'999'}); ch('zwj','👨‍👩‍👧')
step('edit own','GET','/chirps/1/edit',pair=a1)
step('update own','PUT','/chirps/1',{'message':'Edited'},pair=a1); step('update via _method','POST','/chirps/1',{'_method':'PUT','message':'Edited 2'},pair=a1)
step('update lower-case _method','POST','/chirps/1',{'_method':'put','message':'Edited 3'},pair=a1); step('update PATCH','PATCH','/chirps/1',{'message':'x'},pair=a1)
step('update empty','PUT','/chirps/1',{'message':''},pair=a1,ref='/chirps/1/edit'); step('update 256','PUT','/chirps/1',{'message':'y'*256},pair=a1,ref='/chirps/1/edit'); step('update mass','PUT','/chirps/1',{'message':'m','user_id':'2'},pair=a1)
for i in ['9999','abc','1abc','01','-1','1.0','%201','99999999999999999999']: step('edit id '+i,'GET',f'/chirps/{i}/edit',pair=a1)
o=new(); step('login ok other','POST','/login',{'email':'bob@example.com','password':'password1'},pair=o)
step('edit other','GET','/chirps/1/edit',pair=o); step('update other','PUT','/chirps/1',{'message':'h'},pair=o); step('update other invalid','PUT','/chirps/1',{'message':''},pair=o); step('delete other','DELETE','/chirps/1',pair=o)
step('delete missing','DELETE','/chirps/9999',pair=a1)
step('no csrf','POST','/chirps',{'message':'x'},pair=a1,csrf=False); step('bad csrf','POST','/chirps',{'_token':'zz','message':'x'},pair=a1,csrf=False)
step('delete own','DELETE','/chirps/1',pair=a1); step('delete via _method','POST','/chirps/2',{'_method':'DELETE'},pair=a1)
J={'Accept':'application/json'}
step('json chirp invalid','POST','/chirps',{'message':''},pair=a1,headers=J); step('json 404','GET','/chirps/9999/edit',pair=a1,headers=J); step('json 403','DELETE','/chirps/3',pair=o,headers=J); step('json guest','POST','/chirps',{'message':'x'},pair=new(),headers=J); step('json register','POST','/register',{'name':''},pair=new(),headers=J)
step('logout','POST','/logout',pair=a1); step('after logout','GET','/chirps/3/edit',pair=a1)
i=new(); step('intended 1','GET','/chirps/3/edit',pair=i); step('intended 2','POST','/login',{'email':'ann@example.com','password':'password1'},pair=i)
def lg(n,**d): step('login '+n,'POST','/login',d,pair=new(),ref='/login')
lg('wrong password',email='sp@example.com',password='nope'); lg('unknown',email='none@example.com',password='nope'); lg('empty',email='',password=''); lg('bad email',email='x',password='y')
lg('other case',email='BOB@example.com',password='password1'); lg('password spaces',email='sp@example.com',password='  pass word  ')
for v in ['on','1','0','true','false','','yes','off','junk']: lg('remember='+repr(v),email=['uni@example.com','bob@example.com','ann@example.com'][len(v)%3],password='password1',remember=v)
lg('73 bytes',email='long@example.com',password='p'*73)
r=new(); step('remember login','POST','/login',{'email':'ann@example.com','password':'password1','remember':'on'},pair=r)
for s in r:
    for c in list(s.r.cookies):
        if 'session' in c.name: s.r.cookies.clear(c.domain,c.path,c.name)
step('remembered after session loss','GET','/chirps/3/edit',pair=r)
t=new()
for n in range(7): step(f'brute force {n+1}','POST','/login',{'email':'bob@example.com','password':f'bad{n}'},pair=t,ref='/login')
import collections; print('\n',len(res),collections.Counter(x[4] for x in res))
json.dump(res,open('/tmp/parity.json','w'),default=str)
