from pathlib import Path
import statistics as st, math, csv
here = Path(__file__).resolve().parent
def rows(name):
    with (here / (name+'.csv')).open(encoding='utf-8-sig') as f:
        return list(csv.DictReader(f))
def stats(data):
    data=sorted(data)
    return (len(data), round(st.median(data),3), round(data[math.ceil(len(data)*.95)-1],3),round(st.mean(data),3))
def report(data):
    for key in ['visible_ms','click_ms']:
        print(key,stats([float(x[key]) for x in data if float(x[key])>=0]))
print('N, p50, p95, mean')
for name in ['windows','orix','recheck']:
    print(name)
    report(rows(name)[1:])
print('combined ORIX warm (incl. partial run, successful samples per metric)')
report(rows('partial')[1:]+rows('orix')[1:]+rows('recheck')[1:])
data=rows('startup')
for key in ['process_to_listener_ms','idle_working_set_bytes','private_bytes']:
    print(key,stats([float(x[key]) / (1 if key.endswith('ms') else 1048576) for x in data]))
