import ApprovalCard from '@/components/chat/ApprovalCard';
import type { Props } from '@/components/chat/ApprovalCard';
import LoginCard from '@/components/chat/LoginCard';
import TakeoverCard from '@/components/chat/TakeoverCard';
import { wantsLogin, wantsTakeover } from '@/lib/screen';

/** What a nano waits for its owner to do: enter a login, use its browser, or say yes. */
export default function AnswerCard(props: Props) {
    const { nano, card, note } = props;

    if (wantsLogin(card.questions)) {
        return <LoginCard nano={nano} card={card} note={note} />;
    }

    return wantsTakeover(card.questions) ? (
        <TakeoverCard nano={nano} card={card} note={note} />
    ) : (
        <ApprovalCard {...props} />
    );
}
