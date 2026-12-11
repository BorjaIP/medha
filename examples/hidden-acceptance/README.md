# Hidden acceptance, the smallest project that adopts it

`repo/` is what the worker sees and edits. `medha/slugger/hidden/` is the suite it must not see
and cannot write; `verify.md` next to it names a person as its author. Read
[docs/hidden-acceptance.md](../../docs/hidden-acceptance.md) for the threat model and the policy.

```bash
bash repo/visible-test.sh                       # the worker's test: fails on the stub
chmod -R a-w medha/slugger/hidden               # the mount, in its weakest form
bash medha/slugger/hidden/run.sh                # the verdict: fails on the stub
```

`run.sh` refuses to run while the suite is writable by the user running it. In a real setup the
suite lives outside the worker's filesystem namespace (a separate user, a read-only bind mount, a
container volume mounted `:ro`) and `chmod` is only the stand-in this example can ship.
