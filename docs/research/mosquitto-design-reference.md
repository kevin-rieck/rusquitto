# Mosquitto design reference

## Scope and snapshot

Primary source: [eclipse-mosquitto/mosquitto](https://github.com/eclipse-mosquitto/mosquitto).
Local checkout: `../mosquitto-reference/`, outside the learner repository.
Inspected revision: `7ae66ca5cf5e75dca18ba2f6cbdd21453c8e51a5`, from a shallow clone of `master`, not a selected stable release.

This is a focused source-reading note for Phase 1 session cleanup and delivery fan-out, not a complete architecture review or an ADR. Mosquitto is implementation evidence, not a substitute for the MQTT specification or our Phase 1 requirements.

## Findings and Rust implications

### 1. Subscription matching uses a topic hierarchy

Mosquitto's subscription nodes contain children and subscription leaves. Its search follows literal, `+`, and `#` branches rather than scanning every filter. See the [subscription structures][subscription-types] and [`sub__search`][search].

**For rusquitto:** the existing `TopicIndex` already follows this idea. Keep its owned tree and typed `SessionId` values; there is no reason to reproduce C hash macros or raw pointers.

### 2. Session cleanup has a reverse subscription index

Normal subscription insertion records a leaf in both the topic hierarchy and `context->subs`. Session cleanup walks those client-specific links, unlinks the leaves, and prunes empty ancestors. See [`sub__add_normal`][add-normal] and [`sub__clean_session` with its pruning helper][cleanup].

**For rusquitto:** our full-tree `TopicIndex::clear` is a simpler, already-tested approach, but its work grows with the whole index. If disconnect cost becomes a bottleneck, session-owned filter records could enable targeted removal through the existing `remove` method. That is an optimization to evaluate, not a change required for the current exercise. Do not introduce raw back-pointers or shared mutable tree nodes merely to imitate the C representation.

### 3. Shared message content is separate from per-client delivery state

Mosquitto has a base message with a reference count and a per-client message containing a pointer to that base. Outgoing insertion attaches the base message and increments its count; decrementing the final reference frees the stored message. See the [message structures][message-types], [outgoing insertion][outgoing], and [reference-count functions][refcounts].

The C base message also contains mutable bookkeeping. The useful idea is shared content plus separate delivery state, not that the complete C object is immutable.

**Proposed Rust adaptation:** a `Publication` owns its validated topic and payload. Each `Delivery` contains a recipient and an `Arc<Publication>`. The shard creates one `Arc` and clones handles for recipients, without cloning payload bytes. Keep the publication read-only; `Arc` manages shared ownership but is not itself an immutability guarantee for types with interior mutability. No new dependency or hand-written reference counting is needed for this initial slice.

### 4. Socket disconnect and session deletion are different decisions

Mosquitto's disconnect path distinguishes immediate session expiry from keeping a session until later expiry. Forced context cleanup invokes subscription cleanup. See [`context__disconnect`][disconnect] and [`context__cleanup`][context-cleanup].

**For rusquitto:** preserve the connection/session distinction in the Phase 1 plan. Our current volatile policy deletes the session and subscriptions when its connection ends; Mosquitto's persistent-session machinery is outside this exercise.

## Next mentoring slice

Pending interface agreement and a learner-written failing test:

- `publish(sender_id, publication)` rejects an unknown sender.
- Matching recipients receive delivery records sharing one publication.
- A two-recipient test checks routing and shared allocation identity, not merely equal payload contents.

This note does not authorize replacing learner code or copying reference implementation code. It does not adopt Mosquitto's global-state, queueing, persistence, or concurrency design.

## Verification limits

The checkout and cited source paths were inspected. Mosquitto was not built or run, and no interoperability, performance, queue-policy, or protocol-conformance claims were verified. No learner implementation was changed during this source-reading exercise.

[subscription-types]: https://github.com/eclipse-mosquitto/mosquitto/blob/7ae66ca5cf5e75dca18ba2f6cbdd21453c8e51a5/src/mosquitto_broker_internal.h#L390-L409
[search]: https://github.com/eclipse-mosquitto/mosquitto/blob/7ae66ca5cf5e75dca18ba2f6cbdd21453c8e51a5/src/subs.c#L470-L539
[add-normal]: https://github.com/eclipse-mosquitto/mosquitto/blob/7ae66ca5cf5e75dca18ba2f6cbdd21453c8e51a5/src/subs.c#L278-L325
[cleanup]: https://github.com/eclipse-mosquitto/mosquitto/blob/7ae66ca5cf5e75dca18ba2f6cbdd21453c8e51a5/src/subs.c#L719-L802
[message-types]: https://github.com/eclipse-mosquitto/mosquitto/blob/7ae66ca5cf5e75dca18ba2f6cbdd21453c8e51a5/src/mosquitto_broker_internal.h#L426-L442
[outgoing]: https://github.com/eclipse-mosquitto/mosquitto/blob/7ae66ca5cf5e75dca18ba2f6cbdd21453c8e51a5/src/database.c#L662-L685
[refcounts]: https://github.com/eclipse-mosquitto/mosquitto/blob/7ae66ca5cf5e75dca18ba2f6cbdd21453c8e51a5/src/database.c#L308-L322
[disconnect]: https://github.com/eclipse-mosquitto/mosquitto/blob/7ae66ca5cf5e75dca18ba2f6cbdd21453c8e51a5/src/context.c#L252-L305
[context-cleanup]: https://github.com/eclipse-mosquitto/mosquitto/blob/7ae66ca5cf5e75dca18ba2f6cbdd21453c8e51a5/src/context.c#L155-L186
