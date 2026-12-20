# Review Rattle contracts on pull requests

Save this workflow as `.github/workflows/rattle-cover.yml` in a Rattle project. The example uses a Linux runner with stable Rust, Git and Bash. It fetches the commit history so the comparison can start from the common ancestor. The action builds its own locked Rust source and reads the proposed Rattle files from Git objects.

```yaml
name: Rattle contract review
on: pull_request
permissions:
  contents: read

jobs:
  contracts:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6
        with:
          fetch-depth: 0
          persist-credentials: false
      - name: Find the common ancestor
        id: base
        env:
          BASE: ${{ github.event.pull_request.base.sha }}
          HEAD_SHA: ${{ github.event.pull_request.head.sha }}
        run: |
          base=$(git merge-base "$BASE" "$HEAD_SHA")
          echo "sha=$base" >> "$GITHUB_OUTPUT"
      - uses: shbhmrzd/rattle-cover@0aed6a2413927218622068d2db5399bb7e7c379b
        with:
          base: ${{ steps.base.outputs.sha }}
          head: ${{ github.event.pull_request.head.sha }}
          fail-on: never
```

## Reading the job summary

Start in report-only mode. Open a run and look for **Rattle contract review**. A row names the source, function, outcome and field. For example, `self.new.owner` changing from `preserved` to `unmentioned` means the scanner can no longer find a promise about that field on the reported outcome.

Check whether the product requires the owner to stay unchanged. If it does, restore the clause and run the compiler. If the contract intentionally changed, review the callers that depended on it.

Once the findings make sense for the project, change `fail-on` to `regression`. Use `review` if uncertain and structural edits also need a failing check. No issue, comment or separate service is required. The job summary shows at most 100 findings. For the full list, run the CLI locally with `--json`.

## Troubleshooting

- **Unknown revision** — Ensure both commits exist in the checkout. Shallow checkouts may omit the merge base.
- **No supported functions** — Run `rattle-cover analyze path/to/file.rt` to inspect skipped signatures. For the scanner's limits, see [analysis](analysis.md).
- **No changed files** — Git mode reads committed changes to regular `.rt` files. Use two paths to compare uncommitted copies.
