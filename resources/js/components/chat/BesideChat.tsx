import FilePanel from '@/components/chat/FilePanel';
import PullPanel from '@/components/chat/PullPanel';
import SubagentPanel from '@/components/chat/SubagentPanel';
import type { Face, Nano, OpenedFile, OpenedSubagent, PullRequest, Service } from '@/lib/types';

/** What the address says is open beside a chat. There's one at a time. */
export interface Beside {
    subagent: OpenedSubagent | null;
    openedFile: OpenedFile | null;
    /** What it changes loads after that. */
    pull: PullRequest | null;
}

interface Props extends Beside {
    /** The nano that the subagent works for. */
    nano?: Pick<Nano, 'id' | 'name'> & Face;
    services: Service[];
    onClose: () => void;
}

export default function BesideChat(props: Props) {
    const { subagent, openedFile: file, pull, nano, services, onClose } = props;

    if (subagent && nano) {
        return (
            <SubagentPanel
                key={subagent.id}
                subagent={subagent}
                nano={nano}
                services={services}
                onClose={onClose}
            />
        );
    }

    if (file?.href) {
        return <FilePanel key={file.href} file={file} href={file.href} onClose={onClose} />;
    }

    return pull && <PullPanel key={pull.id} pull={pull} onClose={onClose} />;
}
