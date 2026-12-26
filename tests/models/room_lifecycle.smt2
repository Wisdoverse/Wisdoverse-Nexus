; Project the store onto one room, one invitation, one message and its retry key.
(set-logic QF_UF)
(define-fun valid ((room Bool) (invite Bool) (message Bool) (retry Bool)) Bool
  (and (=> (or invite message) room) (=> retry message)))
(push)
(assert (not (valid false false false false)))
(check-sat)
(pop)

(declare-const r Bool)
(declare-const i Bool)
(declare-const m Bool)
(declare-const k Bool)
(declare-const keyed Bool)
(declare-const remove-invite Bool)
(declare-const remove-key Bool)
(assert (valid r i m k))
(push)
; Cancel before writing, create or replace metadata, invite, append,
; remove an invitation or key, delete the room or erase its owner.
(assert (not (and
  (valid r i m k)
  (valid true i m k)
  (=> r (valid r true m k))
  (=> r (valid r i true keyed))
  (valid r (and i (not remove-invite)) m (and k (not remove-key)))
  (valid false false false false))))
(check-sat)
(pop)

; The old deletion could stop after removing only the room metadata.
(assert (and r m k))
(assert (not (valid false i m k)))
(check-sat)
(get-value (r i m k))
