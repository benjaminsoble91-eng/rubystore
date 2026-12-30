#!/bin/bash
cd "$(dirname "$0")"; python3 -c "
from lib import *
apple(reset=True); restart()"; node ui.js "$@"
