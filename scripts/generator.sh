#!/bin/sh
# A generator for `pacto build --generator`: reads a prompt on stdin, answers {"body": ...}.
#
#   export ANTHROPIC_API_KEY=...
#   pacto bench specs/valid --generator "scripts/generator.sh" --state <dir> --fresh
#
# PACTO_MODEL picks the model; the default is the small one, which is what earlier phases
# measured. Nothing here is Pacto's own code: it is the one-command bridge the reports describe
# doing by hand, so that a run can be repeated rather than retold.
set -eu

: "${ANTHROPIC_API_KEY:?set ANTHROPIC_API_KEY to run a model}"
MODEL="${PACTO_MODEL:-claude-haiku-4-5-20251001}"
MAX_TOKENS="${PACTO_MAX_TOKENS:-2048}"

prompt=$(cat)

# jq builds the request so that quotes and newlines in the prompt survive.
request=$(printf '%s' "$prompt" | jq -Rs --arg model "$MODEL" --argjson max "$MAX_TOKENS" '{
  model: $model,
  max_tokens: $max,
  messages: [{role: "user", content: .}]
}')

answer=$(printf '%s' "$request" | curl -sS https://api.anthropic.com/v1/messages \
  --header "x-api-key: $ANTHROPIC_API_KEY" \
  --header "anthropic-version: 2023-06-01" \
  --header "content-type: application/json" \
  --data @-)

if printf '%s' "$answer" | jq -e '.error' > /dev/null 2>&1; then
  printf '%s\n' "$(printf '%s' "$answer" | jq -r '.error.message')" >&2
  exit 1
fi

# The model is asked for one JSON object; some wrap it in a fence, so take the outermost braces.
printf '%s' "$answer" | jq -r '.content[0].text' | sed -n '/{/,/}$/p'
