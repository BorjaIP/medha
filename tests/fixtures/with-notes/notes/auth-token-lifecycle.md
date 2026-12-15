# Auth token lifecycle

> Fixture note: one subject, one file.

Decision: refresh tokens rotate on every use, and the previous token stays valid for
60 seconds so an in-flight request does not fail.
