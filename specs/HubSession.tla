----------------------------- MODULE HubSession -----------------------------
(***************************************************************************)
(* ハブとの接続の手順（crates/ir-hub-server/src/hubs.rs の Hubs と serve_hub）。 *)
(* 性質の番号は、crates/ir-hub-server/src/lib.rs のもの。                   *)
(*                                                                         *)
(* 前提                                                                    *)
(*   ハブは 1 台で、同時に開く接続は 1 つ                                     *)
(*   ハブは 5 秒あけてつなぎ直すので、前の接続の hub の行は、その前に読まれている     *)
(*   ハブは、send の行を 1 つずつ読み、送り終えるか失敗してから返事を返す          *)
(*   ハブが受けた自分の信号の行は、返事の前か、返事から ECHO_WINDOW の間に届く     *)
(* 時間は長さを持たない。時間切れは、待っている間のいつでも起こりうる              *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    Requests,        \* 送信の番号。1 以上
    MaxConnections,  \* ハブがつなぐ回数の上限
    Capacity         \* 1 つの接続で待たせる送信の数（MAX_WAITING）

None == 0
Connections == 1..MaxConnections

VARIABLES
    stage,     \* サーバーから見た接続の段階
    current,   \* Hubs に載っている接続
    queue,     \* 待たせた送信
    sending,   \* 返事を待っている送信
    window,    \* 返事から ECHO_WINDOW がまだ過ぎていない
    toHub,     \* ハブへ届く途中の send の行
    toServer,  \* サーバーへ届く途中の行
    opened,    \* ハブがつないだ回数
    link,      \* ハブが開いている接続
    busy,      \* ハブが赤外線で送っている信号
    echo,      \* ハブが受けた自分の信号を、まだ行にしていない
    answer,    \* 頼んだ側が受け取った結果
    accepted,  \* 待たせた順の送信
    emitted,   \* 赤外線で送り終えた順の送信
    recorded   \* 自分の信号を、受けた信号として記録した

server == <<stage, current, queue, sending, window>>
hub == <<opened, link, busy, echo, emitted>>
vars == <<server, hub, toHub, toServer, answer, accepted, recorded>>

Hello == [type |-> "hub"]
Echo == [type |-> "ir"]
\* request は、どの送信への返事かを確かめるためだけのもの。実際の行には無い
Sent(r) == [type |-> "sent", request |-> r]
Failed(r) == [type |-> "send-error", request |-> r]
IsReply(line) == line.type \in {"sent", "send-error"}

InSeq(x, s) == \E i \in DOMAIN s : s[i] = x

Init ==
    /\ stage = [c \in Connections |-> "unopened"]
    /\ current = None
    /\ queue = [c \in Connections |-> <<>>]
    /\ sending = [c \in Connections |-> None]
    /\ window = [c \in Connections |-> FALSE]
    /\ toHub = [c \in Connections |-> <<>>]
    /\ toServer = [c \in Connections |-> <<>>]
    /\ opened = 0
    /\ link = None
    /\ busy = None
    /\ echo = FALSE
    /\ answer = [r \in Requests |-> "unasked"]
    /\ accepted = <<>>
    /\ emitted = <<>>
    /\ recorded = FALSE

-----------------------------------------------------------------------------
(* 送信を頼む側（Hubs::send） *)

Ask(r) ==
    /\ answer[r] = "unasked"
    /\ IF current # None /\ Len(queue[current]) < Capacity
       THEN /\ queue' = [queue EXCEPT ![current] = Append(@, r)]
            /\ accepted' = Append(accepted, r)
            /\ answer' = [answer EXCEPT ![r] = "waiting"]
       ELSE /\ answer' = [answer EXCEPT ![r] = "failed"]
            /\ UNCHANGED <<queue, accepted>>
    /\ UNCHANGED <<stage, current, sending, window, hub, toHub, toServer, recorded>>

-----------------------------------------------------------------------------
(* ハブ（firmware/src/network.rs と transmitter.rs） *)

Open ==
    /\ link = None
    /\ opened < MaxConnections
    /\ \A c \in Connections : stage[c] # "hello"
    /\ opened' = opened + 1
    /\ link' = opened'
    /\ stage' = [stage EXCEPT ![opened'] = "hello"]
    /\ toServer' = [toServer EXCEPT ![opened'] = <<Hello>>]
    /\ UNCHANGED <<current, queue, sending, window, busy, echo, emitted, toHub, answer, accepted, recorded>>

ReadSend ==
    /\ link # None
    /\ busy = None
    /\ toHub[link] # <<>>
    /\ busy' = Head(toHub[link])
    /\ toHub' = [toHub EXCEPT ![link] = Tail(@)]
    /\ UNCHANGED <<server, opened, link, echo, emitted, toServer, answer, accepted, recorded>>

\* 自分の信号の行は、返事の前にも後にも出る
Finish ==
    /\ busy # None
    /\ \E reply \in {Sent(busy), Failed(busy)}, echoed \in BOOLEAN :
        /\ toServer' = [toServer EXCEPT ![link] = @ \o IF echoed THEN <<Echo, reply>> ELSE <<reply>>]
        /\ echo' = ~echoed
        /\ emitted' = IF reply.type = "sent" THEN Append(emitted, busy) ELSE emitted
    /\ busy' = None
    /\ UNCHANGED <<server, opened, link, toHub, answer, accepted, recorded>>

WriteEcho ==
    /\ echo
    /\ toServer' = [toServer EXCEPT ![link] = Append(@, Echo)]
    /\ echo' = FALSE
    /\ UNCHANGED <<server, opened, link, busy, emitted, toHub, answer, accepted, recorded>>

\* 電源、Wi-Fi、サーバーからの切断のどれでも起こる。送っていた信号は、送り終えたかどうか分からない
Drop ==
    /\ link # None
    /\ link' = None
    /\ busy' = None
    /\ echo' = FALSE
    /\ \/ emitted' = emitted
       \/ busy # None /\ emitted' = Append(emitted, busy)
    /\ UNCHANGED <<server, opened, toHub, toServer, answer, accepted, recorded>>

-----------------------------------------------------------------------------
(* サーバーの接続（serve_hub） *)

\* 接続を終える。返事を待っていた送信と、待たせた送信は失敗になる
Close(c, line) ==
    /\ stage' = [stage EXCEPT ![c] = "closed"]
    /\ current' = IF current = c THEN None ELSE current
    /\ answer' = [r \in Requests |-> IF r = sending[c] \/ InSeq(r, queue[c]) THEN "failed" ELSE answer[r]]
    /\ queue' = [queue EXCEPT ![c] = <<>>]
    /\ sending' = [sending EXCEPT ![c] = None]
    /\ window' = [window EXCEPT ![c] = FALSE]
    /\ toServer' = [toServer EXCEPT ![c] = line]
    /\ UNCHANGED <<hub, toHub, accepted, recorded>>

Join(c) ==
    /\ stage[c] = "hello"
    /\ toServer[c] # <<>>
    /\ stage' = [stage EXCEPT ![c] = "joined"]
    /\ current' = c
    /\ toServer' = [toServer EXCEPT ![c] = Tail(@)]
    /\ UNCHANGED <<queue, sending, window, hub, toHub, answer, accepted, recorded>>

ReadReply(c) ==
    /\ stage[c] = "joined"
    /\ toServer[c] # <<>>
    /\ IsReply(Head(toServer[c]))
    /\ IF sending[c] = None
       THEN Close(c, Tail(toServer[c]))
       ELSE /\ answer' = [answer EXCEPT ![sending[c]] = IF Head(toServer[c]).type = "sent" THEN "ok" ELSE "failed"]
            /\ sending' = [sending EXCEPT ![c] = None]
            /\ window' = [window EXCEPT ![c] = TRUE]
            /\ toServer' = [toServer EXCEPT ![c] = Tail(@)]
            /\ UNCHANGED <<stage, current, queue, hub, toHub, accepted, recorded>>

ReadSignal(c) ==
    /\ stage[c] = "joined"
    /\ toServer[c] # <<>>
    /\ Head(toServer[c]) = Echo
    /\ recorded' = (recorded \/ (sending[c] = None /\ ~window[c]))
    /\ toServer' = [toServer EXCEPT ![c] = Tail(@)]
    /\ UNCHANGED <<server, hub, toHub, answer, accepted>>

\* 前提により、自分の信号の行が届く前には過ぎない
PassWindow(c) ==
    /\ window[c]
    /\ ~(link = c /\ echo)
    /\ ~InSeq(Echo, toServer[c])
    /\ window' = [window EXCEPT ![c] = FALSE]
    /\ UNCHANGED <<stage, current, queue, sending, hub, toHub, toServer, answer, accepted, recorded>>

\* 置き換えられた接続も、待たせた分は続ける
WriteSend(c) ==
    /\ stage[c] = "joined"
    /\ sending[c] = None
    /\ queue[c] # <<>>
    /\ sending' = [sending EXCEPT ![c] = Head(queue[c])]
    /\ queue' = [queue EXCEPT ![c] = Tail(@)]
    /\ toHub' = [toHub EXCEPT ![c] = Append(@, Head(queue[c]))]
    /\ UNCHANGED <<stage, current, window, hub, toServer, answer, accepted, recorded>>

\* H5
GiveUp(c) ==
    /\ stage[c] = "joined"
    /\ sending[c] # None
    /\ Close(c, toServer[c])

\* H6
Replace(c) ==
    /\ stage[c] = "joined"
    /\ current # c
    /\ sending[c] = None
    /\ queue[c] = <<>>
    /\ Close(c, toServer[c])

\* 切れたことが分かるか、SILENCE_TIMEOUT が過ぎる（H7）
NoticeDrop(c) ==
    /\ stage[c] \in {"hello", "joined"}
    /\ link # c
    /\ Close(c, toServer[c])

-----------------------------------------------------------------------------

Serve(c) == Join(c) \/ ReadReply(c) \/ ReadSignal(c) \/ PassWindow(c) \/ WriteSend(c) \/ GiveUp(c) \/ Replace(c) \/ NoticeDrop(c)

Next ==
    \/ \E r \in Requests : Ask(r)
    \/ Open \/ ReadSend \/ Finish \/ WriteEcho \/ Drop
    \/ \E c \in Connections : Serve(c)

\* サーバーの側は止まらない。ハブはいつ止まってもよい
Fairness ==
    \A c \in Connections :
        /\ WF_vars(WriteSend(c))
        /\ WF_vars(GiveUp(c))
        /\ WF_vars(NoticeDrop(c))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
(* 性質 *)

TypeOK ==
    /\ stage \in [Connections -> {"unopened", "hello", "joined", "closed"}]
    /\ {current, link} \subseteq Connections \cup {None}
    /\ sending \in [Connections -> Requests \cup {None}]
    /\ busy \in Requests \cup {None}
    /\ answer \in [Requests -> {"unasked", "waiting", "ok", "failed"}]
    /\ \A c \in Connections : Len(queue[c]) <= Capacity

IsPrefixOrder(s, t) == \A i, j \in DOMAIN s : i < j => \E k, l \in DOMAIN t : k < l /\ t[k] = s[i] /\ t[l] = s[j]

\* H2  ハブに同時に届いている送信は 1 つ。送った順は、待たせた順
OneAtATime ==
    \A c \in Connections :
        Len(toHub[c]) + Len(SelectSeq(toServer[c], IsReply)) + (IF link = c /\ busy # None THEN 1 ELSE 0) <= 1
InOrder == IsPrefixOrder(emitted, accepted)
\* 同じ送信を 2 回は送らない
NotTwice == \A i, j \in DOMAIN emitted : emitted[i] = emitted[j] => i = j

\* H3
EchoIsNotRecorded == ~recorded

\* H4  返事を、別の送信への返事と取り違えない
RepliesMatch ==
    \A c \in Connections : \A i \in DOMAIN toServer[c] :
        stage[c] = "joined" /\ IsReply(toServer[c][i]) => toServer[c][i].request = sending[c]
OkMeansEmitted == \A r \in Requests : answer[r] = "ok" => InSeq(r, emitted)

\* H8  Hubs に載っているのは、つながっている接続だけ。待っている送信は、どれかの接続が持っている
CurrentIsJoined == current # None => stage[current] = "joined"
\* H6  つながっている接続のうち、いちばん新しいものに載る
NewestIsCurrent == \A c \in Connections : stage[c] = "joined" /\ (\A d \in Connections : d > c => stage[d] \in {"unopened", "hello"}) => current = c
WaitingIsHeld == \A r \in Requests : answer[r] = "waiting" => \E c \in Connections : stage[c] = "joined" /\ (sending[c] = r \/ InSeq(r, queue[c]))

\* 頼んだ送信には、いつか結果が返る
EveryRequestIsAnswered == \A r \in Requests : answer[r] = "waiting" ~> answer[r] \in {"ok", "failed"}
\* H6、H7
OldConnectionsClose == \A c \in Connections : (stage[c] = "joined" /\ (current # c \/ link # c)) ~> stage[c] = "closed"
=============================================================================
