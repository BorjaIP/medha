`crlf-project.md` has CRLF on every line: a tool that rewrites a ledger must not turn it into LF, and `medha lint` must still parse it.
`bom-project.md` starts with a UTF-8 BOM and ends without a newline: neither the BOM nor the missing final newline may be added or dropped.
`mixed-project.md` mixes LF and CRLF on purpose: a round trip keeps it byte-identical and a later `lint` check flags it.
