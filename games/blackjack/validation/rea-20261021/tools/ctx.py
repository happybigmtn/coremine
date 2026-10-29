import re,sys
pat,f=sys.argv[1],sys.argv[2]; w=int(sys.argv[3]) if len(sys.argv)>3 else 80; lim=int(sys.argv[4]) if len(sys.argv)>4 else 40
s=open(f,encoding='utf8',errors='replace').read()
for i,m in enumerate(re.finditer(pat,s)):
    if i>=lim: break
    print(m.start(), repr(s[max(0,m.start()-w):m.end()+w]))
