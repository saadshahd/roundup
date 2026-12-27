import json, re, subprocess, sys, glob, os, time
profile, crate, where = sys.argv[1:4]
print('restored', os.path.exists(os.environ['RUNNER_TEMP'] + '/rust-state/restored'), flush=True)
open(where, 'a').write('\n#[allow(dead_code)]\nfn trial_marker() -> u32 { 41 }\n')
sel = subprocess.run(['python3', 'loop/affected.py', 'rust-lane', f'ci{profile}', ''], check=True, stdout=subprocess.PIPE, text=True).stdout.split()
print('selection', sel, flush=True)
s = time.time()
subprocess.run(['cargo', 'build', '--tests', *sel, '--timings'], check=True)
print('seconds', round(time.time() - s))
html = open(sorted(glob.glob('target/cargo-timings/cargo-timing-2*.html'))[-1]).read()
units = json.loads(re.search(r'const UNIT_DATA = (\[.*?\]);', html, re.S).group(1))
for u in sorted(units, key=lambda u: u['start']):
    if u['duration'] > 0.8: print(f"{u['start']:6.1f} {u['duration']:6.1f} {u['name']} {u['target']}")
