"""Lists the constructor numbers (speeds, ranges) next to every goal in registerGoals.

usage: extract_goal_speeds.py <out.json>   (needs the extracted 26.3 server jar and javap)
Numbers are the float/double/int constants pushed between `new <Goal>` and its constructor call.
"""
import json
import re
import subprocess
import sys
import zipfile

JAR = "vanilla/26.3/versions/26.3/server-26.3.jar"
z = zipfile.ZipFile(JAR)
names = [
    n[:-6].replace("/", ".")
    for n in z.namelist()
    if n.startswith("net/minecraft/world/entity/") and n.endswith(".class") and "$" not in n
]
out = {}
for cls in names:
    text = subprocess.run(["javap", "-cp", JAR, "-p", "-c", cls], capture_output=True, text=True).stdout
    for method in ("registerGoals", "addBehaviourGoals"):
        start = text.find(f"void {method}();")
        if start < 0:
            continue
        body = text[start:].split("\n\n")[0]
        goals, cur, prio = [], None, None
        for line in body.splitlines():
            m = re.search(r":\s+(iconst_(\d)|bipush\s+(\d+))\s*$", line)
            if m:
                prio = int(m.group(2) or m.group(3))
            n = re.search(r"new\s+#\d+\s+// class (\S+)", line)
            if n and ("Goal" in n.group(1) or "Targeting" in n.group(1)):
                cur = {"prio": prio, "goal": n.group(1).split("/")[-1], "nums": []}
                goals.append(cur)
                continue
            if cur is not None:
                c = re.search(r"(dconst_(\d)|fconst_(\d)|iconst_(\d)|(?:ldc2_w|ldc)\s+#\d+\s+// (?:double|float) ([-\d.eE]+)|bipush\s+(\d+)|sipush\s+(\d+))", line)
                if c:
                    v = next(g for g in c.groups()[1:] if g is not None)
                    cur["nums"].append(v)
                if "invokespecial" in line and "<init>" in line and cur["goal"] in line:
                    cur = None
        if goals:
            out.setdefault(cls.split(".")[-1], []).extend(goals)
json.dump(out, open(sys.argv[1], "w"), indent=1)
print(len(out))
