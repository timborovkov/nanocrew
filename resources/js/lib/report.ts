/** GitHub's form for a bug, with only the version filled in. */
export function reportLink(version: string): string {
    const query = new URLSearchParams({ template: 'bug.yml', setup: `Nanocrew ${version}` });

    return `https://github.com/timborovkov/nanocrew/issues/new?${query}`;
}
