---
project: ran
milestone: m1
round: 3
kpi: "cat kpi.txt --direction up"
gates: [plan, review]
budget:
  tokens: 400k
  wall: 3h
  calls: 400
  attempts: 9
stages:
  plan:   {model: opus, tokens: 60k}
  apply:  {model: sonnet, tokens: 300k}
  verify: {model: none, tokens: 40k}
night: 02:00-06:00
night-days: mon-sun
---

# Loop
