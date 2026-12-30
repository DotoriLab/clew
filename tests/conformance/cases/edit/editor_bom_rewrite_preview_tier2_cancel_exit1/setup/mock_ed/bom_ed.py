import os, pathlib, sys
p = pathlib.Path(sys.argv[1])
p.write_text('편집기로 고친 새 한국어 규칙 본문.\r\n', encoding='utf-8-sig')
os.utime(p, ns=(1, 1))
