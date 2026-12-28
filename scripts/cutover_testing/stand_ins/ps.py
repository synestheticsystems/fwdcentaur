"""Stands in for `ps`, by which cutover.py looks among the processes of the machine. It is the real one, but at
those of its calls that STAND_IN_PS_FAILS_AT names, counted from 1, it does nothing but end with an error."""

import os
import sys

with open(os.path.join(os.environ["STAND_IN_RECORD"], "calls-of-ps"), "a+") as calls:
    calls.write(".")
    calls.seek(0)
    call = len(calls.read())
if str(call) in os.environ["STAND_IN_PS_FAILS_AT"].split(","):
    sys.exit("this look is made to fail:\nfor a reason that has a line of its own")
os.execv("/bin/ps", ["ps", *sys.argv[1:]])
