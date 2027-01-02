import sys,json,glob,re,collections
S=sys.argv[1]  # a folder with the logs of the runs
ALT={'1.2':['1.2','0.012'],'1.9':['1.9','0.019']}
src=open('tests/evals.rs').read()
pr={k:re.search(r'const '+k.upper()+r': &str = "(.*?)";',src,re.S).group(1) for k in('places','offers','figures')}
R=[];
for f in sorted(glob.glob(S+'*.log')):
    p=f.split('/')[-1][0]
    for l in open(f):
        if l[:6]=='TRIAL ': r=json.loads(l[6:]); r['p']=p; R.append(r)
print('runs',len(R),'cost',sum(r['cost'] for r in R)+.0014)
g=collections.defaultdict(list)
for r in R: g[(r['model'].split('/')[1][:8],r['format'],r['offer'])].append(r)
for k,rs in sorted(g.items()):
    want=[r for r in rs if r['case'] in pr and r['status']!='waiting']
    used=[r for r in want if r['tries']]; page=[r for r in want if 'make_page' in r['calls'] and not r['tries']]
    first=[r for r in used if r['tries'][0]['valid']]; end=[r for r in used if any(t['valid'] for t in r['tries'])]
    within=[r for r in used if any(t['valid'] for t in r['tries'][:3])]
    str_=0
    for r in used:
        t=r['tries'][0]
        if not t['valid'] and isinstance(t['given'].get('layout'),str): str_+=1
    ok=[t for r in used for t in r['tries'][:1] if t['valid']]
    print(k,'asked',len(want),'used',len(used),'page',len(page),'| first ok',len(first),'(+string',str_,') within2fix',len(within),'end',len(end),'| cost/ok %.4f'%(sum(r['cost'] for r in used)/max(1,len(end))),'in/ok',sum(r['input'] for r in used)//max(1,len(end)),'out/ok',sum(r['output'] for r in used)//max(1,len(end)),'size',{c:sum(t['size'] for r in used if r['case']==c for t in r['tries'] if t['valid'])//max(1,sum(1 for r in used if r['case']==c for t in r['tries'] if t['valid'])) for c in pr})
fact=collections.defaultdict(lambda:[0,0,0])
for r in R:
    if r['case'] not in pr or not r['tries'] or (r['case']=='places' and r['p']=='A'): continue
    v=[t for t in r['tries'] if t['valid']]
    if not v: continue
    t=v[-1] if len(v)==1 else max(v,key=lambda t:-len(t['missing'])); s=json.dumps(t['tree'],ensure_ascii=False)
    m=[x for x in t['missing'] if not any(a in s for a in ALT.get(x,[]))]
    k=(r['model'].split('/')[1][:8],r['case']); fact[k][0]+=1; fact[k][1]+=not m; fact[k][2]+=all(x.startswith('pictures/') for x in m)
    nums=set(re.findall(r'\d[\d.,:]*\d|\d',re.sub(r'\.jpg','',s))); src_=pr[r['case']].replace(',','')
    if r['case']!='offers':
        new=[n for n in nums if n.replace(',','') not in src_]
        if new: print('NEW',k,r['format'],r['p'],r['round'],new)
for k,v in sorted(fact.items()): print(k,'layouts',v[0],'all facts',v[1],'all but pictures',v[2])
for r in R:
    for t in r['tries']:
        if t['valid'] and r['case']=='places':
            s=json.dumps(t['tree'],ensure_ascii=False); i=s.find('Pikku'); 
            print('MYRSKY',r['model'][:8],r['p'],r['format'],re.sub(r'"(component|variant|text|children|child|label|value)": ?','',s[i:i+330]).replace('"','')[:230])
for w in ['Turku','Helsinki','Espoo']:
    print(w,sum(w in json.dumps(r,ensure_ascii=False) for r in R))
