# init

Run `release-plz init` to interactively generate `.github/workflows/release-plz.yml`.
Install the [GitHub CLI](https://cli.github.com/) (`gh`) and sign in first.
Release-plz uses `gh` to read repository settings and store any tokens you choose to use
as repository secrets.

For a complete GitHub Actions setup guide, see the [Quickstart](../github/quickstart.md).

## Use a GitHub App with OIDC

Run `release-plz init --github-app-oidc` to trigger CI on release PRs and tags
without storing a personal access token or an app private key.

During the [public preview](https://docs.github.com/en/actions/how-tos/secure-your-work/security-harden-deployments/workload-federation-in-github-apps),
you need a private GitHub App owned by the repository's organization.
The wizard guides you through installing the app, configuring a
[workload federation policy](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/creating-a-workload-federation-policy-for-a-github-app)
for pushes to your default branch, and setting the `APP_CLIENT_ID` repository variable.
Leave the environment claim out of the app policy so both jobs can authenticate.

If you also choose [trusted publishing](https://crates.io/docs/trusted-publishing),
require the `release-plz` environment in each crate's trusted publisher settings.
Both jobs need OIDC to authenticate as the app. Only the release job uses that environment,
so the job that opens release PRs can't request a publishing token.

If crates.io already trusts the workflow without an environment, migrate in this order.

1. Deploy `environment: release-plz` on the existing release job only.
   Wait for older runs to finish.
2. Replace each unrestricted publisher for this workflow with one that requires `release-plz`.
3. Deploy the generated workflow. Keep the environment on the release job if you roll back.

If your crates already require a different environment, pause releases until the workflow
and crates.io settings match.
