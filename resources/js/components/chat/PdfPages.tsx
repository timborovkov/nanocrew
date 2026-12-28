interface Props {
    /** How wide each is for its height. */
    pages: number[];
    /** Where the file is downloaded from. */
    href: string;
}

/** The pages of a PDF, as pictures that the server draws once they're nearly in sight. */
export default function PdfPages({ pages, href }: Props) {
    const drawn = pages.map((shape, index) => ({
        shape,
        number: index + 1,
        src: `${href}?page=${index + 1}`,
    }));

    return (
        <ol className="mx-auto flex w-full max-w-4xl flex-col gap-4 p-5">
            {drawn.map(({ shape, number, src }) => (
                <li key={src}>
                    <img
                        src={src}
                        alt={`Page ${number} of ${pages.length}`}
                        loading="lazy"
                        // Without room for each from the start, all of them would be in sight at once...
                        style={{ aspectRatio: shape }}
                        className="w-full rounded-sm object-contain border bg-card text-label text-muted-foreground"
                    />
                </li>
            ))}
        </ol>
    );
}
