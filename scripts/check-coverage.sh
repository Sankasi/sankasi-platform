#!/usr/bin/env bash
# BL4675: coverage honesty — every COVERAGE.md row marked done must name at
# least one test that exists and passes. Without --fix it verifies and exits
# non-zero on any violation (CI gate). With --fix it downgrades rows whose
# tests are missing or failing to partial and regenerates the Summary counts.
set -uo pipefail
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
COVERAGE="$REPO_ROOT/docs/COVERAGE.md"
export PATH="$HOME/.cargo/bin:$PATH"
FIX=0
[[ "${1:-}" == "--fix" ]] && FIX=1
python3 - "$COVERAGE" "$REPO_ROOT" "$FIX" <<'PYEOF'
import re, sys, subprocess, os
coverage, root, fix = sys.argv[1], sys.argv[2], sys.argv[3] == '1'

name_of = {}
for base in ('crates', 'apps'):
    d = os.path.join(root, base)
    if not os.path.isdir(d):
        continue
    for sub in sorted(os.listdir(d)):
        toml = os.path.join(d, sub, 'Cargo.toml')
        if os.path.isfile(toml):
            m = re.search(r'^name\s*=\s*"([^"]+)"', open(toml).read(), re.M)
            if m:
                name_of[sub] = m.group(1)
ALIAS = {
 'crm':'apps/crm','sales':'apps/sales','mobile_web':'apps/mobile-web','mobile-web':'apps/mobile-web',
 'flow_engine':'flow','analytics_store':'analytics-store','field_service':'field-service',
 'knowledge_base':'knowledge','cpq_revenue':'cpq','in_country_pack':'payroll-in',
 'hr_core':'hr','commerce_b2b':'commerce-b2b','warehouse_ewm':'warehouse-ewm',
 'trade_compliance':'trade-compliance','us_country_pack':'packs','formula_engine':'formula',
 'script_runtime':'script','grc_sod':'grc-sod','performance_learning':'performance-learning',
}
def resolve(token):
    token = token.strip('`')
    if token.startswith('sankasi-'):
        token = token[len('sankasi-'):]
    for cand in (token, ALIAS.get(token), token.replace('_','-'), token.replace('-','_')):
        if cand and cand in name_of:
            return name_of[cand]
    return None

lines = open(coverage).read().split('\n')
row_re = re.compile(r'^\| (\d+) \|')

# collect per-package test references from done rows
refs = {}
rows = []
for i, l in enumerate(lines):
    if not ('| done |' in l and row_re.match(l)):
        continue
    parts = l.split('|')
    num = parts[1].strip()
    tail = '|'.join(parts[6:])
    m = re.search(r'`([a-z0-9_-]+)`', tail)
    if not m:
        m = re.search(r'\bsankasi-([a-z0-9-]+)', tail)
    pkg = resolve(m.group(1)) if m else None
    toks = set(re.findall(r'\bbl\d{4}_[a-z0-9_]+\b', tail))
    for a, b in re.findall(r'`(?:[a-z0-9_]+::)*([a-z0-9_]+)::([a-z0-9_]+)`', tail):
        toks.add(a or b)
    for t in re.findall(r'tests? `([A-Za-z0-9_]+)`', tail):
        toks.add(t)
    rows.append((i, num, pkg, toks))
    if pkg and toks:
        refs.setdefault(pkg, set()).update(toks)

# discover the actual test set per package once
available = {}
for pkg in sorted(refs):
    r = subprocess.run(['cargo','test','-p',pkg,'--','--list'],
                       cwd=root, capture_output=True, text=True)
    names = set()
    for l in (r.stdout or '').splitlines():
        if ': test' in l:
            full = l.rsplit(': test',1)[0].strip()
            names.add(full)
            names.add(full.rsplit('::',1)[-1])
    available[pkg] = names

# verify each referenced test exists; then run the ones found
run_ok = {}
run_failed = set()
for pkg, toks in sorted(refs.items()):
    av = available[pkg]
    for t in sorted(toks):
        full = t if t in av else None
        if full is None:
            cands = [p for p in av if p.endswith('::' + t)]
            if len(cands) == 1:
                full = cands[0]
        if full is None:
            continue
        r = subprocess.run(['cargo','test','-p',pkg,full,'--','--exact'],
                           cwd=root, capture_output=True, text=True)
        if r.returncode == 0 and 'test result: ok' in (r.stdout or ''):
            run_ok.setdefault(pkg, set()).add(t)
        else:
            run_failed.add((pkg, t))

downgraded = []
kept = 0
for i, num, pkg, toks in rows:
    if not toks or not pkg:
        downgraded.append((i, num, 'no named test' if not toks else 'unknown crate'))
        continue
    ok = [t for t in toks if t in run_ok.get(pkg, set())]
    if ok:
        kept += 1
    else:
        why = 'test missing'
        for t in sorted(toks):
            if (pkg, t) in run_failed:
                why = 'test ' + t + ' fails'
                break
        downgraded.append((i, num, why))

for i, num, why in sorted(downgraded):
    if fix:
        lines[i] = lines[i].replace('| done |', '| partial |', 1)
    print('row ' + num + ': ' + why)

if fix:
    def counts(rng):
        done = part = plan = 0
        for l in rng:
            if row_re.match(l):
                if '| done |' in l: done += 1
                elif '| partial |' in l: part += 1
                elif '| planned |' in l: plan += 1
        return done, part, plan
    vendor_rng = {'Salesforce': [], 'SAP': []}
    engine_rng = {}
    cur = None
    for l in lines:
        if l.startswith('## Salesforce'): cur = 'Salesforce'
        elif l.startswith('## SAP'): cur = 'SAP'
        elif l.startswith('## ') and not l.startswith('### '): cur = None
        if cur: vendor_rng[cur].append(l)
        if row_re.match(l):
            eng = l.split('|')[3].strip()
            engine_rng.setdefault(eng, []).append(l)
    td = tp = tn = 0
    vrows = []
    for v in ('Salesforce','SAP'):
        d,p,n = counts(vendor_rng[v]); t = d+p+n
        td+=d; tp+=p; tn+=n
        vrows.append('| ' + v + ' | ' + str(t) + ' | ' + str(d) + ' | ' + str(p) + ' | ' + str(n) + ' | ' + str(round(d*100/t) if t else 0) + '% |')
    erows = []
    for eng in sorted(engine_rng):
        d,p,n = counts(engine_rng[eng]); t = d+p+n
        erows.append('| ' + eng + ' | ' + str(t) + ' | ' + str(d) + ' | ' + str(p) + ' | ' + str(n) + ' | ' + str(round(d*100/t) if t else 0) + '% |')
    total = td+tp+tn
    s = '\n'.join(lines)
    s = re.sub(r'\*\*Last updated:\*\*.*', '**Last updated:** 6 Dec 2026 by BL4675', s)
    s = re.sub(r'\*\*Total rows:\*\*.*', '**Total rows:** ' + str(total) + ' | **Done:** ' + str(td) + ' (' + str(round(td*100/total)) + '%) | **Partial:** ' + str(tp) + ' | **Planned:** ' + str(tn), s)
    def repl_block(text, header, rws):
        pat = re.compile(re.escape(header) + r'\n\|[- |]+\|\n(?:\|.*\n?)+')
        body = header + '\n|--------|------|------|---------|---------|--------|\n' + '\n'.join(rws) + '\n'
        return pat.sub(body, text, count=1)
    s = repl_block(s, '### By Vendor', vrows)
    s = repl_block(s, '### By Engine', erows)
    open(coverage,'w').write(s)

print('done rows kept with passing tests: ' + str(kept) + '; downgraded: ' + str(len(downgraded)))
sys.exit(1 if (not fix and downgraded) else 0)
PYEOF
