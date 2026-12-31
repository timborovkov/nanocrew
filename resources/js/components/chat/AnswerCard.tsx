import ApprovalCard from '@/components/chat/ApprovalCard';
import type { Props } from '@/components/chat/ApprovalCard';
import InquiryCard from '@/components/chat/InquiryCard';
import LoginCard from '@/components/chat/LoginCard';
import PaymentCard from '@/components/chat/PaymentCard';
import TakeoverCard from '@/components/chat/TakeoverCard';
import { wantsAnswers, wantsLogin, wantsTakeover, wantsToPay } from '@/lib/screen';

/** What a nano waits for its owner to do: enter a login, look at a payment, answer a server, use its browser, or say yes. */
export default function AnswerCard(props: Props) {
    const { nano, card, note } = props;

    if (wantsAnswers(card.questions)) {
        return <InquiryCard {...props} />;
    }

    if (wantsLogin(card.questions)) {
        return <LoginCard nano={nano} card={card} note={note} />;
    }

    if (wantsToPay(card.questions)) {
        return <PaymentCard nano={nano} card={card} note={note} />;
    }

    return wantsTakeover(card.questions) ? (
        <TakeoverCard nano={nano} card={card} note={note} />
    ) : (
        <ApprovalCard {...props} />
    );
}
