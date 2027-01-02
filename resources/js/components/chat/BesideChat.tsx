import CodingPanel from '@/components/chat/CodingPanel';
import FilePanel from '@/components/chat/FilePanel';
import PullPanel from '@/components/chat/PullPanel';
import type { PullNano } from '@/components/chat/PullPanel';
import SubagentPanel from '@/components/chat/SubagentPanel';
import type {
    Face,
    Nano,
    OpenedCoding,
    OpenedFile,
    OpenedSubagent,
    PullRequest,
    Service,
} from '@/lib/types';

/** What the address says is open beside a chat. There's one at a time. */
export interface Beside {
    subagent: OpenedSubagent | null;
    /** Only a nano's own chat has these. */
    openedCoding?: OpenedCoding | null;
    openedFile: OpenedFile | null;
    /** What it changes loads after that. */
    pull: PullRequest | null;
}

interface Props extends Beside {
    /** The nano that the subagent or coding agent works for. */
    nano?: Pick<Nano, 'id' | 'name'> & Face;
    /** Who gets comments on the pull request. */
    pullNano?: PullNano;
    /** The group that this is beside, if it isn't a nano's own chat. */
    group?: number;
    services: Service[];
    onClose: () => void;
}

export default function BesideChat(props: Props) {
    const {
        subagent,
        openedCoding: coding,
        openedFile: file,
        pull,
        nano,
        pullNano,
        group,
        services,
        onClose,
    } = props;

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

    if (coding && nano) {
        return <CodingPanel key={coding.id} session={coding} nano={nano} onClose={onClose} />;
    }

    if (file?.href) {
        return <FilePanel key={file.href} file={file} href={file.href} onClose={onClose} />;
    }

    return (
        pull && (
            <PullPanel key={pull.id} pull={pull} nano={pullNano} group={group} onClose={onClose} />
        )
    );
}
