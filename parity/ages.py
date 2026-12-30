"""Compare the "x days ago" texts for 51 ages. usage: ages.py PHP_DATABASE RUST_DATABASE (ports 8001 and 8002)"""
import sqlite3,re,sys,datetime,requests
ages=[0,1,2,5,9,30,44,59,61,90,119,121,1800,3590,3610,5400,7190,7210,40000,86000,86500,130000,172700,172900,5*86400+9,6.6*86400,7*86400+60,10*86400,13.5*86400,14*86400+60,20*86400,27*86400,28*86400+60,29.5*86400,30*86400+60,31*86400+60,45*86400,59*86400+60,62*86400,100*86400,200*86400,340*86400,360*86400,364*86400,366*86400,500*86400,725*86400,732*86400,3000*86400,-5,-100]
now=datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None,microsecond=0); out=[]
for db,base in ((sys.argv[1],'http://localhost:8001'),(sys.argv[2],'http://localhost:8002')):
    c=sqlite3.connect(db); c.execute('delete from chirps'); c.execute('delete from users'); c.execute("insert into users(id,name,email,password,created_at,updated_at) values(1,'A','a+b c&é@example.com','x','2026-01-01 00:00:00','2026-01-01 00:00:00')")
    for i,a in enumerate(ages):
        t=(now-datetime.timedelta(seconds=a)).strftime('%Y-%m-%d %H:%M:%S'); c.execute('insert into chirps(user_id,message,created_at,updated_at) values(1,?,?,?)',(f'm{i}',t,t))
    c.commit(); h=requests.get(base).text
    p=re.findall(r'text-base-content/60">\s*([^<·]*?)\s*</p>.*?mt-1">\s*(m\d+)',h,re.S); out.append({m:x for x,m in p}); print(re.findall(r'avatars[^"]+',h)[0])
bad=0
for i,a in enumerate(ages):
    x,y=out[0].get(f'm{i}'),out[1].get(f'm{i}')
    if x!=y: bad+=1; print(f'{a/86400:9.3f} d {int(a):>10} s | {x} | {y}')
print(bad,'of',len(ages),'differ')
