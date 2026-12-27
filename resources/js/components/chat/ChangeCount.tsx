interface Props {
    additions: number;
    deletions: number;
}

/** How many lines came and went. */
export default function ChangeCount({ additions, deletions }: Props) {
    return (
        <span className="whitespace-nowrap tabular-nums">
            <span className="text-status-working">
                <span className="sr-only">Lines added: </span>+{additions.toLocaleString()}
            </span>{' '}
            <span className="text-destructive">
                <span className="sr-only">Lines removed: </span>−{deletions.toLocaleString()}
            </span>
        </span>
    );
}
