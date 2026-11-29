import subprocess,re,sys,zipfile,json
J="vanilla/26.3/versions/26.3/server-26.3.jar"
z=zipfile.ZipFile(J)
names=[n[:-6].replace('/','.') for n in z.namelist() if n.startswith('net/minecraft/world/entity/') and n.endswith('.class') and '$' not in n]
out={}
for c in names:
    r=subprocess.run(["javap","-cp",J,"-p","-c",c],capture_output=True,text=True).stdout
    m=re.search(r"void (registerGoals|addBehaviourGoals)\(\);(.*?)\n\n",r,re.S)
    if not m: continue
    body=r[r.index("void registerGoals();") if "void registerGoals();" in r else r.index("void addBehaviourGoals();"):]
    body=body.split("\n\n")[0]
    goals=[];prio=None
    for line in body.splitlines():
        mm=re.search(r":\s+(iconst_(\d)|bipush\s+(\d+))\s*$",line)
        if mm: prio=int(mm.group(2) or mm.group(3))
        n=re.search(r"new\s+#\d+\s+// class (\S+)",line)
        if n and ('Goal' in n.group(1) or 'Targeting' in n.group(1)):
            goals.append((prio,n.group(1).split('/')[-1]))
    if goals: out[c.split('.')[-1]]=goals
json.dump(out,open(sys.argv[1],'w'))
print(len(out))
