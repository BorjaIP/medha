#!/usr/bin/env bash

set -u

sensitive=(
  '.github/workflows/**' '.github/actions/**' '.gitlab-ci.yml' 'Jenkinsfile*' '.circleci/**'
  'azure-pipelines*.yml' '.travis.yml' 'bitbucket-pipelines.yml'
  '*CODEOWNERS' '.pr_agent.toml'
  'package.json' 'package-lock.json' 'yarn.lock' 'pnpm-lock.yaml' 'requirements*.txt' 'Pipfile'
  'Pipfile.lock' 'pyproject.toml' 'poetry.lock' 'uv.lock' 'Cargo.toml' 'Cargo.lock' 'go.mod' 'go.sum'
  'pom.xml' 'build.gradle*' 'Gemfile' 'Gemfile.lock' 'composer.json' 'composer.lock'
  '*Dockerfile*' 'docker-compose*.yml' 'docker-compose*.yaml' '*.dockerfile'
  '*.tf' '*.tfvars' '*.hcl'
  '*migrations*/**' '*migration*' 'db/migrate/**' 'alembic/**'
  '.github/scripts/**' 'docs/review-contract.md'
)

number() { [[ ${1:-} =~ ^[0-9]+$ ]]; }

if ! number "${CHANGED_LINES:-}" || ! number "${MAX_CHANGED_LINES:-}"; then
  echo "CHANGED_LINES and MAX_CHANGED_LINES must be whole numbers" >&2
  exit 2
fi

hold=0
while IFS= read -r path || [ -n "$path" ]; do
  path="${path%$'\r'}"
  [ -n "$path" ] || continue
  for pattern in "${sensitive[@]}"; do
    if [[ $path == $pattern || $path == */$pattern || ${path##*/} == $pattern ]]; then
      echo "sensitive path: $path ($pattern)"
      hold=1
      break
    fi
  done
done

if [ "$CHANGED_LINES" -gt "$MAX_CHANGED_LINES" ]; then
  echo "size: $CHANGED_LINES changed lines exceeds the cap $MAX_CHANGED_LINES"
  hold=1
fi

exit "$hold"
