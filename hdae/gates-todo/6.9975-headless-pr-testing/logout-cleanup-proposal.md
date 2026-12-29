# Proposed corrective gate: OLM logout cleanup

Owner approved this correction and continued bounded harness repair. The
authoritative correction is [Gate 6.9974](../6.9974-olm-logout-cleanup/GATE.md);
implementation c42f36f is integrated in this branch as 40763f2. The original
proposal below is retained for its scope and delivery decision.

Goal: GUI logout returns to a usable greeter with no stale active-session record
or surviving owned desktop processes, including when logind terminates the PAM
worker before its normal cleanup runs.

Scope: make the surviving OLM parent own reliable, identity-checked final cleanup
of its ended session. Preserve normal PAM/session cleanup, privilege checks and
fresh-session registration. Diagnose the worker exit status accurately.
Non-goals: authentication bypasses, headless OLM backend, changes to Workspace
isolation, new production endpoints or administrator policy changes.

Acceptance: the new full GUI session regression passes; a second login/logout
cycle works; abrupt authenticated-worker exit cleans the matching session only;
unrelated processes and a newer session record are not affected. Existing OLM
unit tests and strict Clippy pass. Run real Rocky GUI/PAM/logind checks with SELinux
enforcing, retaining source and binary identities and failure artifacts.

Delivery: recommend a dedicated `hdae/olm-logout-cleanup` branch from current main,
with focused signed-off correction and regression commits and a future PR. Reuse
the new harness from the active testing branch for verification; document tested
source combinations. No push/PR/merge is authorized. Owner review is required;
keep the testing gate partial until corrected logout behavior is verified.
