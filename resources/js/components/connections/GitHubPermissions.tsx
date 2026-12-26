const TOKEN_PAGE = 'https://github.com/settings/personal-access-tokens/new';

/** What a token for GitHub has to allow, by the names on GitHub's own page. */
const PERMISSIONS = [
    { name: 'Contents', access: 'Read and write', why: 'to clone, commit and push' },
    { name: 'Pull requests', access: 'Read and write', why: 'to open and answer them' },
    { name: 'Issues', access: 'Read and write', why: 'to open and answer them' },
    { name: 'Actions', access: 'Read-only', why: 'to see why a check failed' },
    {
        name: 'Workflows',
        access: 'Read and write',
        why: 'only if nanos may change files in .github/workflows',
    },
];

/** Says which token to make at GitHub, and what to allow it. */
export default function GitHubPermissions() {
    return (
        <div className="space-y-2 text-body-sm text-muted-foreground">
            <p>
                Make a{' '}
                <a
                    href={TOKEN_PAGE}
                    target="_blank"
                    rel="noreferrer"
                    className="text-link hover:underline"
                >
                    fine-grained token at GitHub
                </a>
                . Under Repository access, pick the repositories your nanos work in. Then add these
                repository permissions:
            </p>
            <ul aria-label="Permissions for the token" className="list-disc space-y-1 pl-5">
                {PERMISSIONS.map(({ name, access, why }) => (
                    <li key={name}>
                        <span className="text-foreground">
                            {name}: {access}
                        </span>
                        , {why}
                    </li>
                ))}
            </ul>
            <p>
                Leave out the rest, above all Administration and Secrets. If nanos should only read,
                choose Read-only everywhere and leave out Workflows.
            </p>
        </div>
    );
}
