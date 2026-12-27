/** A repository that someone's connection to GitHub can see. */
export interface Repository {
    /** Such as `mara/shop`. */
    name: string;
    private: boolean;
}

export type Repositories =
    | { state: 'not_connected' }
    | { state: 'trouble'; problem: string }
    | {
          state: 'found';
          repositories: Repository[];
          /** Whether coding agents get the token too, which they need for a private one. */
          on_computers: boolean;
      };

/** One to pick. `other` is what someone typed that their own account doesn't have. */
export type RepositoryOption = Repository & { other?: true };

const SHOWN = 100;

/** The repository someone typed, or whose address they pasted. The server has the last word. */
export function repositoryOf(typed: string): string | undefined {
    const name = typed
        .trim()
        .replace(/^(https:\/\/)?(www\.)?github\.com\//i, '')
        .replace(/\/+$/, '')
        .replace(/\.git$/, '');

    return /^[\w.-]+\/[\w.-]+$/.test(name) ? name : undefined;
}

/** What to pick from for a search, and how many more there are. */
export function repositoryOptions(
    known: Repository[],
    query: string,
): { options: RepositoryOption[]; more: number } {
    const typed = repositoryOf(query);
    const wanted = (typed ?? query.trim()).toLowerCase();
    const found = known.filter(({ name }) => name.toLowerCase().includes(wanted));
    const isKnown = found.some(({ name }) => name.toLowerCase() === wanted);
    const options: RepositoryOption[] = found.slice(0, SHOWN);

    if (typed && !isKnown) {
        options.push({ name: typed, private: false, other: true });
    }

    return { options, more: Math.max(found.length - SHOWN, 0) };
}

/** What someone should know about the one they picked. */
export function repositoryHint(name: string, from: Repositories | undefined): string | undefined {
    if (from?.state !== 'found' || from.on_computers) {
        return undefined;
    }

    return from.repositories.some((known) => known.name === name && known.private)
        ? 'It’s private, so agents can’t get it until you turn on “Sign in git and gh with this token” for GitHub, under Apps.'
        : undefined;
}
