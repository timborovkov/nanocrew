interface Props {
    /** Whether whoever sees it only has a link. */
    alone?: boolean;
}

/** Says why HTML may look unfinished on an install that loads no libraries. */
export default function MissingLibraries({ alone = false }: Props) {
    return (
        <p className="shrink-0 border-b bg-card px-5 py-2 text-body print:hidden">
            Something may be missing here. This uses a library or a font from another site, and this
            Nanocrew doesn’t load any.
            {!alone &&
                ' Whoever runs it can change that in Settings, under Privacy. Or ask for a version without.'}
        </p>
    );
}
