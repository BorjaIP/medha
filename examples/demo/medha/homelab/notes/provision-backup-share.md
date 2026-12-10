# Backup share

One SMB share, one dataset, snapshots every four hours and a weekly copy off the machine.

The share is provisioned from the host's storage definition rather than by hand, so a rebuild is one
command and the retention policy lives in the same file as the data layout.
