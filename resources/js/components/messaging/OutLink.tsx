/** A link to another site. */
export default function OutLink({ to, children }: { to: string; children: string }) {
    return (
        <a
            href={to}
            target="_blank"
            rel="noreferrer"
            className="font-medium text-link hover:underline"
        >
            {children}
        </a>
    );
}
