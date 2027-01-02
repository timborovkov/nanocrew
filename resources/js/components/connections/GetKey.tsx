/** Leads to where a service gives out its keys. */
export default function GetKey({ page }: { page: string }) {
    return (
        <p className="text-body-sm text-muted-foreground">
            Get a key from{' '}
            <a
                href={page}
                target="_blank"
                rel="noreferrer"
                className="text-link wrap-anywhere hover:underline"
            >
                {page.replace('https://', '').split('?')[0]}
            </a>
            .
        </p>
    );
}
