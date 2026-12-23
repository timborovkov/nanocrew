import CopyButton from '@/components/chat/CopyButton';

/** Something to paste in another app, in full, with a button that copies it. */
export default function CopyLine({ label, text }: { label: string; text: string }) {
    return (
        <div className="space-y-1">
            <p className="text-label text-muted-foreground">{label}</p>
            <div className="flex items-start gap-1 rounded-lg bg-muted p-1 ps-2.5">
                <code className="min-w-0 flex-1 self-center font-mono text-label break-all select-all">
                    {text}
                </code>
                <CopyButton label={`Copy ${label.toLowerCase()}`} read={() => text} />
            </div>
        </div>
    );
}
