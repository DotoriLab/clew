# clew-run
import runpy
import sys

sys.path.insert(0, '<REPO_ROOT>')
runpy.run_module("clew", run_name="__main__", alter_sys=True)
