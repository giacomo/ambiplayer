# Code signing with SignPath Foundation

Releases are built by `.github/workflows/release.yml`. It signs them as soon as the steps below are
done, and publishes them unsigned until then.

1. Turn on two-factor authentication for every GitHub account with write access.
2. Publish a release that contains the setup, then apply at <https://signpath.org/apply>. Read the
   [terms](https://signpath.org/terms.html) first.
3. After acceptance, in SignPath: create the project `ambiplayer` with the signing policy
   `release-signing` and the two artifact configurations `program` and `setup` from the folder
   `artifact-configurations`. Link the GitHub trusted build system and install the SignPath GitHub
   App for the repository.
4. In the GitHub repository under **Settings → Secrets and variables → Actions**, add the secret
   `SIGNPATH_API_TOKEN` and the variable `SIGNPATH_ORGANIZATION_ID`.
5. In the code signing policy (`README.md`, `docs/index.html`), replace the note that releases are
   not signed yet.

Each release then waits for two approvals in SignPath, first for the program and then for the setup.
