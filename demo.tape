Output docs/images/demo.gif
Require medha
Set Shell "bash"
Set FontSize 13
Set Width 900
Set Height 300
Set Padding 14
Set Theme "Catppuccin Mocha"
Set TypingSpeed 30ms
Set Framerate 10

Hide
Type `export V=$(mktemp -d) R=/tmp/atlas-api PS1="$ " && export MEDHA_VAULTS=$V && rm -rf $R && git init -q -b fix/404 $R && git -C $R config user.name a && git -C $R config user.email a@a && git -C $R commit -q --allow-empty -m init && cp -r examples/demo/medha $V/ && sed -i "s|^repo: .*|repo: $R|" $V/medha/atlas-api/project.md && printf 'written-by: me\ncommand: echo 12 passed\n' > $V/medha/atlas-api/verify.md && m() { medha --vault $V --no-color "$@" 2>&1; } && t() { awk -v s="slug::$1" '/^- \[/{p=index($0,s)>0} p' $V/medha/atlas-api/project.md | grep -E "slug|Run:|Trace:" | cut -c1-112; }`
Enter
Type "clear"
Enter
Show

Type "# the agent picks a task from the board"
Enter
Type "m list --project atlas-api --status backlog | head -3"
Enter
Sleep 3s
Type "clear"
Enter

Type "# it claims the task: backlog becomes in-progress"
Enter
Type `m start --project atlas-api fix-404-on-missing-layer --no-baseline demo --run "claude-code · repo $R · branch fix/404 · base $(git -C $R rev-parse --short HEAD)" >/dev/null; t fix-404-on-missing-layer`
Enter
Sleep 5s
Type "clear"
Enter

Type "# it verifies and hands over: the Run and Trace lines land"
Enter
Type `git -C $R commit -q --allow-empty -m "fix: 404 on unknown layer"; m verify --project atlas-api fix-404-on-missing-layer >/dev/null; m review --project atlas-api fix-404-on-missing-layer --trace "PR #42 · 3 files · +58 -4" >/dev/null; t fix-404-on-missing-layer`
Enter
Sleep 7s
