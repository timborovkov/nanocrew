import { CircleAlertIcon } from 'lucide-react';

/** Something to know about a nano's latest work, though it didn't fail. */
export default function ChatRemark({ children }: { children: string }) {
    return (
        <p role="status" className="flex gap-2 text-body-sm wrap-anywhere text-muted-foreground">
            <CircleAlertIcon aria-hidden="true" className="mt-px size-4 shrink-0" />
            {children}
        </p>
    );
}
