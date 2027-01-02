import CopyButton from '@/components/chat/CopyButton';
import { Input } from '@/components/ui/input';

/** The address of a link, on one line, with a button that copies it. */
export default function LinkLine({ address }: { address: string }) {
    return (
        <div className="flex items-center gap-1">
            <Input
                readOnly
                aria-label="Link"
                value={address}
                className="min-w-0 flex-1 text-body-sm"
                onFocus={(event) => event.target.select()}
            />
            <CopyButton label="Copy link" read={() => address} />
        </div>
    );
}
