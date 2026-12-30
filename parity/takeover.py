"""Point the port at a database that the PHP application made and used, then use both on it.

The original is in `$PARITY_ROOT/php` (default `..`), with `php artisan migrate` ready to run.
`$CHIRPER_BIN` is the program of the port. Two checks fail, and the README says why:
a password of more than 72 bytes, and the cookies of the PHP application.
"""
import os,re,shutil,sqlite3,subprocess,sys,time,requests
ROOT=os.environ.get('PARITY_ROOT','..'); W=os.path.abspath(ROOT); DB='/tmp/shared.sqlite'
for f in (DB,DB+'-wal',DB+'-shm'):
    if os.path.exists(f): os.remove(f)
open(DB,'w').close()
penv={**os.environ,'DB_DATABASE':DB,'APP_URL':'http://localhost:8011'}
renv={**os.environ,'DATABASE_PATH':DB,'BIND_ADDR':'127.0.0.1:8012','APP_SECRET':'test','BCRYPT_ROUNDS':'4'}
BIN=os.environ.get('CHIRPER_BIN','target/release/chirper'); RD='.'
def rust(*a,**e): r=subprocess.run([BIN,*a],cwd=RD,env={**renv,**e},capture_output=True,text=True); return (r.stdout+r.stderr).strip()
subprocess.run(['php','artisan','migrate','--force','-q'],cwd=W+'/php',env=penv,check=True)
ps=[subprocess.Popen(['php','-S','127.0.0.1:8011','../vendor/laravel/framework/src/Illuminate/Foundation/resources/server.php'],cwd=W+'/php/public',env=penv,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)]
time.sleep(1); P,R='http://localhost:8011','http://localhost:8012'
def tok(s,b,p): return re.search(r'name="_token" value="([^"]+)"',s.get(b+p).text)[1]
def post(s,b,form,path,**d): return s.post(b+path,data={'_token':tok(s,b,form),**d})
def login(b,e,p,s=None): s=s or requests.Session(); t=post(s,b,'/login','/login',email=e,password=p,remember='on').text; return s,('Welcome back!' in t, (re.findall(r'text-error">(.*?)<',t) or [''])[0])
def check(n,ok,x=''): print('OK  ' if ok else 'FAIL',n,x)
try:
    long='L'*80; s=requests.Session()
    for n,e,p in (('Ann','ann@example.com','password1'),('Long','long@example.com',long),('Caps','Mixed@Example.com','password1')):
        s=requests.Session(); t=post(s,P,'/register','/register',name=n,email=e,password=p,password_confirmation=p).text; assert 'Welcome to Chirper' in t; post(s,P,'/','/chirps',message=f'PHP chirp of {n}')
    phps,_=login(P,'ann@example.com','password1')
    hash0=sqlite3.connect(DB).execute('select password from users').fetchall()
    print('PHP hash:',hash0[0][0][:7],'| sessions:',sqlite3.connect(DB).execute('select typeof(last_activity),count(*) from sessions group by 1').fetchall())
    ps.append(subprocess.Popen([BIN],cwd=RD,env=renv,stdout=open('/tmp/shared-rust.log','w'),stderr=subprocess.STDOUT)); time.sleep(1.5)
    r=requests.get(R+'/'); check('feed shows the PHP rows',r.status_code==200 and r.text.count('PHP chirp of')==3,r.status_code)
    for e,p in (('ann@example.com','password1'),('Mixed@Example.com','password1'),('long@example.com',long)):
        rs,(ok,m)=login(R,e,p); check(f'PHP user {e} signs in on Rust',ok,m)
        if e[0]=='a': ann=rs
    c=requests.Session()
    for k in phps.cookies: c.cookies.set(k.name,k.value,domain='localhost.local' if 0 else k.domain,path='/')
    print('PHP cookies:',[k.name for k in phps.cookies]); check('PHP browser cookies keep the user signed in on Rust','Logout' in c.get(R+'/').text)
    c2=requests.Session(); 
    for k in ann.cookies: c2.cookies.set(k.name,k.value,domain=k.domain,path='/')
    print('Rust cookies:',[k.name for k in ann.cookies]); 
    t=post(ann,R,'/','/chirps',message='Rust chirp').text; check('Rust writes a chirp','Rust chirp' in t)
    t=requests.get(P+'/').text; check('PHP reads the Rust chirp','Rust chirp' in t and 'seconds ago' in t)
    rs=requests.Session(); t=post(rs,R,'/register','/register',name='New',email='new@example.com',password='password9',password_confirmation='password9').text
    check('Rust registers a user','Welcome to Chirper' in t); check('that user signs in on PHP',login(P,'new@example.com','password9')[1][0])
    d=sqlite3.connect(DB); print(d.execute('select id,substr(password,1,7),length(remember_token),created_at from users').fetchall()); print(d.execute('select message,created_at,updated_at from chirps').fetchall())
    check('stored hashes of PHP users unchanged',d.execute('select password from users where id<4').fetchall()==hash0)
    print('sessions:',d.execute('select typeof(last_activity),count(*),min(last_activity) from sessions group by 1').fetchall())
    r2=requests.get(P+'/').status_code; print('PHP after Rust session rows:',r2, '| Rust errors:',[l[:300] for l in open('/tmp/shared-rust.log') if l.startswith('error')][:3])
finally:
    for p in ps: p.terminate()
