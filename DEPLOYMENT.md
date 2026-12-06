# Deployment

This file tells you how to deploy the OpenLore review app
(`https://app.openlore.jeffbailey.us`) and how to turn on GitHub sign-in.

The full runbooks are in `deploy/`:

- `deploy/README.md`: the host, the prerequisites and the
  [Go-live checklist](deploy/README.md#go-live-checklist).
- `deploy/review-app/README.md`: the review app's day-to-day commands.
- `deploy/indexer/README.md`: the indexer.

This file does not repeat them.

## How a deploy works

A version tag does not deploy the review app. A tag only makes a release of
the CLI. To deploy the review app, do these steps:

1. Push the commit to `main`.
2. Wait until CI is green for that commit. CI builds and signs the image.
3. Run the deploy with the full 40-character commit SHA:

   ```sh
   deploy/ops.sh review-app deploy "$(git rev-parse HEAD)"
   ```

The deploy does these steps on the host:

1. It copies the host files, including `compose.yaml`.
2. It writes the secrets from SSM into the secrets folder.
3. It starts the new image.
4. It waits 90 seconds for `/readyz`.

If the app does not become ready, the deploy rolls back by itself.

## Where the settings are

The app reads two types of setting when it starts:

| Type | Where you set it | How it gets to the app |
|------|------------------|------------------------|
| Environment variables (not secret) | `deploy/review-app/host/compose.yaml`, under `environment:` | The deploy copies the file to `/pds/app/compose.yaml`. |
| Secret files | SSM Parameter Store, as a SecureString under `/openlore/prod/review-app/` | `render-secrets.sh` writes each parameter to `/pds/app/secrets/<name>`. The container reads that folder as `SECRETS_DIR` (`/run/secrets`). |

The last part of the parameter name is the file name. For example, the
parameter `/openlore/prod/review-app/github-oauth-client-secret` becomes the
file `github-oauth-client-secret`.

Do not put a secret in `compose.yaml`, in `/pds/app/.env` or in a commit. The
deploy overwrites `/pds/app/.env` with the image digest only.

## Turn on GitHub sign-in

GitHub sign-in needs two values from one GitHub OAuth App:

| Value | Secret? | Where it goes |
|-------|---------|---------------|
| Client ID | No. It is in every redirect to GitHub. | `GITHUB_OAUTH_CLIENT_ID` in `deploy/review-app/host/compose.yaml` |
| Client secret | Yes | SSM parameter `/openlore/prod/review-app/github-oauth-client-secret` |

The app uses the two values together:

- No client ID: the app does not show GitHub sign-in. It ignores the secret
  file. This is the default.
- A client ID and no secret: the app does not start. The deploy rolls back.
- A client ID and a secret: the app shows GitHub sign-in.

Thus, put the secret into SSM before you deploy the client ID.

### 1. Register the OAuth App on GitHub

1. On GitHub, go to **Settings > Developer settings > OAuth Apps** and click
   **New OAuth App**. Use an organization's settings instead if the
   organization must own the app.
2. Fill in the form:

   | Field | Value |
   |-------|-------|
   | Application name | `OpenLore` |
   | Homepage URL | `https://app.openlore.jeffbailey.us` |
   | Authorization callback URL | `https://app.openlore.jeffbailey.us/github/oauth/callback` |
   | Enable Device Flow | Off |

3. Click **Register application**.
4. Copy the **Client ID** from the app page.
5. Click **Generate a new client secret**. Copy the secret immediately.
   GitHub shows it one time only.

Use an **OAuth App**. Do not use a GitHub App. The review app asks for no
scope, so GitHub gives it only the user's public identity. The app keeps no
GitHub user token.

The callback URL must be the same as `APP_ORIGIN` in `compose.yaml`, followed
by `/github/oauth/callback`. If you change the origin, change the callback URL
on GitHub too.

### 2. Put the client secret into SSM

Type the secret at the prompt. This keeps it out of your shell history and out
of the terminal output:

```sh
printf 'GitHub client secret: '; IFS= read -rs V; echo
AWS_PROFILE=jeff aws ssm put-parameter --region us-east-1 \
  --type SecureString \
  --name /openlore/prod/review-app/github-oauth-client-secret \
  --value "$V" --overwrite
unset V
```

Make sure that the parameter exists. This command shows the name only, not
the value:

```sh
AWS_PROFILE=jeff aws ssm get-parameters-by-path --region us-east-1 \
  --path /openlore/prod/review-app/ --query 'Parameters[].Name'
```

The host role can already read every parameter under this path. You do not
have to change IAM.

### 3. Put the client ID into compose.yaml

Add one line under `environment:` in `deploy/review-app/host/compose.yaml`:

```yaml
    environment:
      APP_ORIGIN: https://app.openlore.jeffbailey.us
      # ...
      GITHUB_OAUTH_CLIENT_ID: <client ID from step 1>
```

Commit the change and push it to `main`.

### 4. Deploy

When CI is green for that commit, deploy it:

```sh
deploy/ops.sh review-app deploy "$(git rev-parse HEAD)"
deploy/ops.sh review-app status
```

### 5. Make sure that it works

1. Open `https://app.openlore.jeffbailey.us`. The page must show a button for
   GitHub sign-in next to the ATProto sign-in form.
2. Sign in with ATProto. Go to the GitHub page and connect a GitHub account.
   GitHub shows its consent screen with no permissions requested.
3. Sign out. Sign in with GitHub. The app must open the queue of the DID that
   you connected in step 2.

If the deploy rolled back, run `deploy/ops.sh review-app status` and read the
last logs. The message
`github-oauth-client-secret is not set, but a GitHub application is configured`
tells you that step 2 is not done.

## Change the client secret

The app reads secrets only when it starts. To change the secret, do these
steps:

1. On the GitHub app page, click **Generate a new client secret**. The old
   secret continues to work.
2. Put the new secret into SSM (step 2 above).
3. Run `deploy/ops.sh review-app redeploy`. This writes the secrets again and
   restarts the app.
4. Do the checks in step 5.
5. On GitHub, delete the old secret.

## Turn off GitHub sign-in

1. Remove the `GITHUB_OAUTH_CLIENT_ID` line from `compose.yaml`, then commit,
   push and deploy.
2. Optional: delete the SSM parameter, then run
   `deploy/ops.sh review-app redeploy`. The redeploy removes the secret file
   from the host.

When GitHub sign-in is off, users sign in with ATProto only. The GitHub
accounts that users connected stay connected.

## ATProto sign-in

ATProto sign-in (Bluesky, Blacksky and any other ATProto server) needs no new
setting. It uses the `client-jwk` secret that the
[Go-live checklist](deploy/README.md#go-live-checklist) step 7 already
requires.
