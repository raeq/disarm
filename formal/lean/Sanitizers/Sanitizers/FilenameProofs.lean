import Sanitizers.Filename
import Sanitizers.Lists

/-!
# General theorems about `sanitize_filename`

For every ASCII input, every separator, every `max_length`, every platform and both
`preserve_extension` values. Induction and case analysis only: no `native_decide`, no
`sorry`.

| Theorem | Statement |
|---|---|
| `sanitize_ne_nil` | P1: the output is never empty |
| `sanitize_no_leading_dot_space`, `sanitize_no_trailing_dot_space` | P6 |
| `sanitize_not_dot`, `sanitize_not_dotdot` | P2: never `"."` or `".."` |
| `sanitize_chars` | every character is a separator character or one `dropped` rejects |
| `sanitize_legal` | P3/P4: with a separator free of them, no illegal, control or whitespace character |
| `sanitize_length` | P7: at most `max_length` characters (bytes, on ASCII) when `max_length > 0` |

These are about `sanitize`, the code as found at `595fbda`. The last section proves them
again for `sanitizeNow`, the code as it is now, with three more:

| Theorem | Statement |
|---|---|
| `sanitizeNow_ne_nil`, `..._not_dot`, `..._not_dotdot`, `..._no_leading_dot_space`, `..._no_trailing_dot_space`, `..._chars`, `..._legal`, `..._length` | as above |
| `sanitizeNow_legal_of_sepOK` | P3/P4 for every separator `validate_separator` accepts |
| `sanitizeNow_not_reserved` | P8: on `universal` and `windows`, never a device name as Windows reads the name |
| `sanitizeNow_idem_of_settled` | P9 wherever the passes settle |
-/

set_option linter.deprecated false  -- `if_pos` / `if_neg` read better here than their replacements

namespace Sanitizers.Filename

open Sanitizers.Lists

theorem rtrim_eq (p : Char → Bool) (l : List Char) : Filename.rtrim p l = Lists.rtrim p l := rfl

/-! ## `finalize_name` -/

theorem finalize_ne_nil (n : List Char) : finalize n ≠ [] := by
  unfold finalize
  simp only
  split
  · simp
  · rename_i h
    intro h'
    rw [h'] at h
    simp at h

theorem finalize_cases (n : List Char) :
    finalize n = ['_'] ∨ finalize n = Lists.rtrim isDS (n.dropWhile isDS) := by
  unfold finalize
  simp only
  split
  · exact Or.inl rfl
  · exact Or.inr rfl

theorem finalize_head {n : List Char} {c : Char} (h : (finalize n).head? = some c) :
    isDS c = false := by
  rcases finalize_cases n with h1 | h1
  · rw [h1] at h; simp at h; subst h; decide
  · rw [h1] at h
    exact head_dropWhile (head_rtrim h)

theorem finalize_last {n : List Char} {c : Char} (h : (finalize n).getLast? = some c) :
    isDS c = false := by
  rcases finalize_cases n with h1 | h1
  · rw [h1] at h; simp at h; subst h; decide
  · rw [h1] at h
    exact getLast_rtrim h

theorem finalize_mem {n : List Char} {c : Char} (h : c ∈ finalize n) : c = '_' ∨ c ∈ n := by
  rcases finalize_cases n with h1 | h1
  · rw [h1] at h; simp at h; exact Or.inl h
  · rw [h1] at h; exact Or.inr (mem_of_mem_dropWhile (mem_of_mem_rtrim h))

theorem finalize_length (n : List Char) : (finalize n).length ≤ max 1 n.length := by
  rcases finalize_cases n with h1 | h1
  · rw [h1]; exact Nat.le_max_left _ _
  · rw [h1]
    have a := length_rtrim_le isDS (n.dropWhile isDS)
    have b := length_dropWhile_le (p := isDS) n
    omega

/-! ## The whole function ends in `finalize` -/

/-- Every return path of `sanitize` is `finalize` of something (L337, L374). -/
theorem sanitize_is_finalize (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) :
    ∃ n, sanitize text sep ml p pe = finalize n := by
  unfold sanitize
  simp only
  split
  · exact ⟨_, rfl⟩
  · exact ⟨_, rfl⟩

theorem sanitize_ne_nil (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) :
    sanitize text sep ml p pe ≠ [] := by
  obtain ⟨n, h⟩ := sanitize_is_finalize text sep ml p pe
  rw [h]; exact finalize_ne_nil n

theorem sanitize_no_leading_dot_space (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool)
    {c : Char} (h : (sanitize text sep ml p pe).head? = some c) : c ≠ '.' ∧ c ≠ ' ' := by
  obtain ⟨n, hn⟩ := sanitize_is_finalize text sep ml p pe
  rw [hn] at h
  have := finalize_head h
  unfold isDS at this
  constructor <;> intro e <;> subst e <;> simp at this

theorem sanitize_no_trailing_dot_space (text sep : List Char) (ml : Nat) (p : Platform)
    (pe : Bool) {c : Char} (h : (sanitize text sep ml p pe).getLast? = some c) :
    c ≠ '.' ∧ c ≠ ' ' := by
  obtain ⟨n, hn⟩ := sanitize_is_finalize text sep ml p pe
  rw [hn] at h
  have := finalize_last h
  unfold isDS at this
  constructor <;> intro e <;> subst e <;> simp at this

theorem sanitize_not_dot (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) :
    sanitize text sep ml p pe ≠ ['.'] := by
  intro h
  have := sanitize_no_leading_dot_space text sep ml p pe (c := '.') (by rw [h]; rfl)
  exact this.1 rfl

theorem sanitize_not_dotdot (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) :
    sanitize text sep ml p pe ≠ ['.', '.'] := by
  intro h
  have := sanitize_no_leading_dot_space text sep ml p pe (c := '.') (by rw [h]; rfl)
  exact this.1 rfl

/-! ## Character set -/

/-- The property every output character has: it came from the separator, or it is a
character the platform's filter lets through. -/
def Good (p : Platform) (sep : List Char) (c : Char) : Prop := c ∈ sep ∨ dropped p c = false

theorem good_dot (p : Platform) (sep : List Char) : Good p sep '.' := by
  right; cases p <;> decide

theorem good_underscore (p : Platform) (sep : List Char) : Good p sep '_' := by
  right; cases p <;> decide

theorem stemLoop_good (p : Platform) (sep : List Char) :
    ∀ (l : List Char) (prev : Bool) (c : Char), c ∈ stemLoop p sep l prev → Good p sep c
  | [], _, c, h => by simp [stemLoop] at h
  | x :: xs, prev, c, h => by
    unfold stemLoop at h
    split at h
    · split at h
      · rcases List.mem_append.mp h with h' | h'
        · exact Or.inl h'
        · exact stemLoop_good p sep xs true c h'
      · exact stemLoop_good p sep xs prev c h
    · rename_i hx
      rcases List.mem_cons.mp h with h' | h'
      · subst h'; right; simpa using hx
      · exact stemLoop_good p sep xs false c h'

theorem stripSepF_sub (sep : List Char) :
    ∀ (n : Nat) (l : List Char) (c : Char), c ∈ stripSepF sep n l → c ∈ l
  | 0, l, c, h => by simpa [stripSepF] using h
  | n + 1, l, c, h => by
    unfold stripSepF at h
    split at h
    · exact List.mem_of_mem_take (stripSepF_sub sep n _ c h)
    · exact h

theorem stripSepF_length (sep : List Char) :
    ∀ (n : Nat) (l : List Char), (stripSepF sep n l).length ≤ l.length
  | 0, l => by simp [stripSepF]
  | n + 1, l => by
    unfold stripSepF
    split
    · have := stripSepF_length sep n (l.take (l.length - sep.length))
      simp only [List.length_take] at this
      omega
    · exact Nat.le_refl _

theorem cleanStem_good (p : Platform) (sep stem : List Char) (c : Char)
    (h : c ∈ cleanStem p sep stem) : Good p sep c := by
  unfold cleanStem at h
  rw [rtrim_eq] at h
  have h1 := mem_of_mem_dropWhile (mem_of_mem_rtrim h)
  unfold stripSep at h1
  exact stemLoop_good p sep stem true c (stripSepF_sub sep _ _ c h1)

theorem cleanExt_good (p : Platform) (sep e : List Char) (c : Char) (h : c ∈ cleanExt p e) :
    Good p sep c := by
  unfold cleanExt at h
  rcases List.mem_cons.mp h with h' | h'
  · subst h'; exact good_dot p sep
  · right
    have := (List.mem_filter.mp h').2
    simpa using this

theorem applyMax_sub (name : List Char) (ext : Option (List Char)) (ml : Nat) (pe : Bool)
    (c : Char) (h : c ∈ applyMax name ext ml pe) : c ∈ name ∨ ∃ e, ext = some e ∧ c ∈ e := by
  unfold applyMax at h
  by_cases h0 : (ml == 0 || name.length ≤ ml) = true
  · rw [if_pos h0] at h; exact Or.inl h
  · rw [if_neg h0] at h
    cases pe with
    | false => exact Or.inl (List.mem_of_mem_take h)
    | true =>
      cases ext with
      | none => exact Or.inl (List.mem_of_mem_take h)
      | some e =>
        simp only [if_true] at h
        by_cases h1 : e.length ≥ ml
        · rw [if_pos h1] at h; exact Or.inl (List.mem_of_mem_take h)
        · rw [if_neg h1] at h
          rcases List.mem_append.mp h with h' | h'
          · exact Or.inl (List.mem_of_mem_take h')
          · exact Or.inr ⟨e, rfl, h'⟩

theorem sext_good (p : Platform) (sep : List Char) (ext : Option (List Char)) :
    ∀ e, ext.map (cleanExt p) = some e → ∀ c ∈ e, Good p sep c := by
  intro e he c hc
  cases ext with
  | none => simp at he
  | some x =>
    simp at he
    subst he
    exact cleanExt_good p sep x c hc

theorem getD_good (p : Platform) (sep : List Char) (ext : Option (List Char)) :
    ∀ c ∈ (ext.map (cleanExt p)).getD [], Good p sep c := by
  intro c hc
  cases ext with
  | none => simp at hc
  | some x => simp at hc; exact cleanExt_good p sep x c hc

theorem applyMax_good (p : Platform) (sep : List Char) (name : List Char)
    (ext : Option (List Char)) (ml : Nat) (pe : Bool)
    (hn : ∀ c ∈ name, Good p sep c) (he : ∀ e, ext = some e → ∀ c ∈ e, Good p sep c) :
    ∀ c ∈ applyMax name ext ml pe, Good p sep c := by
  intro c hc
  rcases applyMax_sub name ext ml pe c hc with h | ⟨e, h1, h2⟩
  · exact hn c h
  · exact he e h1 c h2

theorem finalize_good (p : Platform) (sep n : List Char) (hn : ∀ c ∈ n, Good p sep c) :
    ∀ c ∈ finalize n, Good p sep c := by
  intro c hc
  rcases finalize_mem hc with h | h
  · subst h; exact good_underscore p sep
  · exact hn c h

/-- Every output character is from the separator or passes the platform's filter. -/
theorem sanitize_chars (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) :
    ∀ c ∈ sanitize text sep ml p pe, Good p sep c := by
  unfold sanitize
  simp only
  generalize hsp : split pe (rtrim isDS (collapse (collapse text))) = sp
  obtain ⟨stem, ext⟩ := sp
  simp only
  have hr : ∀ c ∈ cleanStem p sep stem, Good p sep c := cleanStem_good p sep stem
  have hx := sext_good p sep ext
  have hg := getD_good p sep ext
  have hname : ∀ c ∈ cleanStem p sep stem ++ (ext.map (cleanExt p)).getD [], Good p sep c := by
    intro c hc
    rcases List.mem_append.mp hc with h | h
    · exact hr c h
    · exact hg c h
  have hname' : ∀ c ∈ '_' :: (cleanStem p sep stem ++ (ext.map (cleanExt p)).getD []),
      Good p sep c := by
    intro c hc
    rcases List.mem_cons.mp hc with h | h
    · subst h; exact good_underscore p sep
    · exact hname c h
  split
  · exact finalize_good p sep _ (applyMax_good p sep _ _ ml pe hname' hx)
  · apply finalize_good
    have h0 := applyMax_good p sep _ _ ml pe hname hx
    split
    · apply applyMax_good p sep _ _ ml pe _ hx
      intro c hc
      rcases List.mem_cons.mp hc with h | h
      · subst h; exact good_underscore p sep
      · exact h0 c h
    · exact h0

/-- P3/P4 on every platform: when the separator itself passes the filter, the output holds
no illegal, control or whitespace character. -/
theorem sanitize_legal (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool)
    (hsep : ∀ c ∈ sep, dropped p c = false) :
    ∀ c ∈ sanitize text sep ml p pe, dropped p c = false := by
  intro c hc
  rcases sanitize_chars text sep ml p pe c hc with h | h
  · exact hsep c h
  · exact h

/-! ## Length -/

theorem applyMax_length (name : List Char) (ext : Option (List Char)) (ml : Nat) (pe : Bool)
    (hml : 0 < ml) : (applyMax name ext ml pe).length ≤ ml := by
  unfold applyMax
  split
  · rename_i h
    simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq] at h
    omega
  · split
    · split
      · rename_i e _
        split
        · simp only [List.length_take]; omega
        · rename_i h2
          simp only [List.length_append, List.length_take]
          omega
      · simp only [List.length_take]; omega
    · simp only [List.length_take]; omega

theorem sanitize_length (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool)
    (hml : 0 < ml) : (sanitize text sep ml p pe).length ≤ ml := by
  unfold sanitize
  simp only
  generalize split pe (rtrim isDS (collapse (collapse text))) = sp
  obtain ⟨stem, ext⟩ := sp
  simp only
  split
  · have a := finalize_length (applyMax ('_' :: (cleanStem p sep stem ++ (ext.map (cleanExt p)).getD []))
      (ext.map (cleanExt p)) ml pe)
    have b := applyMax_length ('_' :: (cleanStem p sep stem ++ (ext.map (cleanExt p)).getD []))
      (ext.map (cleanExt p)) ml pe hml
    omega
  · split
    · rename_i f0 _
      have a := finalize_length (applyMax ('_' :: applyMax (cleanStem p sep stem ++ (ext.map (cleanExt p)).getD [])
        (ext.map (cleanExt p)) ml pe) (ext.map (cleanExt p)) ml pe)
      have b := applyMax_length ('_' :: applyMax (cleanStem p sep stem ++ (ext.map (cleanExt p)).getD [])
        (ext.map (cleanExt p)) ml pe) (ext.map (cleanExt p)) ml pe hml
      omega
    · have a := finalize_length (applyMax (cleanStem p sep stem ++ (ext.map (cleanExt p)).getD [])
        (ext.map (cleanExt p)) ml pe)
      have b := applyMax_length (cleanStem p sep stem ++ (ext.map (cleanExt p)).getD [])
        (ext.map (cleanExt p)) ml pe hml
      omega

/-! ## The code as it is now (`sanitizeNow`)

The same properties for the model of the library as it is now, and two that the code as
found did not have: P8 for every input (`sanitizeNow_not_reserved`), and P9 wherever the
passes settle (`sanitizeNow_idem_of_settled`; `Bounded.lean` checks that they settle on
the grid). -/

/-- A property of every pass's output holds of what `settle` returns: its input when that
is a pass's output, or a later pass's output. -/
theorem settle_induct (sep : List Char) (ml : Nat) (p : Platform) (pe : Bool)
    (P : List Char → Prop) (hpass : ∀ t, P (pass sep ml p pe t)) :
    ∀ (n : Nat) (name : List Char), P name → P (settle sep ml p pe n name)
  | 0, _, h => h
  | n + 1, name, h => by
    unfold settle
    simp only
    split
    · exact h
    · exact settle_induct sep ml p pe P hpass n _ (hpass name)

theorem sanitizeNow_induct (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool)
    (P : List Char → Prop) (hpass : ∀ t, P (pass sep ml p pe t)) :
    P (sanitizeNow text sep ml p pe) :=
  settle_induct sep ml p pe P hpass _ _ (hpass _)

theorem recheck_is_finalize (p : Platform) (sext : Option (List Char)) (ml : Nat) (pe : Bool)
    (n : List Char) : ∃ m, recheck p sext ml pe (finalize n) = finalize m := by
  unfold recheck
  split
  · exact ⟨_, rfl⟩
  · exact ⟨_, rfl⟩

/-- Both return paths of a pass end in `finalize_name` (L506, L521). -/
theorem pass_is_finalize (sep : List Char) (ml : Nat) (p : Platform) (pe : Bool)
    (t : List Char) : ∃ n, pass sep ml p pe t = finalize n := by
  unfold pass
  exact recheck_is_finalize _ _ ml pe _

theorem sanitizeNow_is_finalize (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) :
    ∃ n, sanitizeNow text sep ml p pe = finalize n :=
  sanitizeNow_induct text sep ml p pe (fun o => ∃ n, o = finalize n)
    (pass_is_finalize sep ml p pe)

theorem sanitizeNow_ne_nil (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) :
    sanitizeNow text sep ml p pe ≠ [] := by
  obtain ⟨n, h⟩ := sanitizeNow_is_finalize text sep ml p pe
  rw [h]; exact finalize_ne_nil n

theorem sanitizeNow_no_leading_dot_space (text sep : List Char) (ml : Nat) (p : Platform)
    (pe : Bool) {c : Char} (h : (sanitizeNow text sep ml p pe).head? = some c) :
    c ≠ '.' ∧ c ≠ ' ' := by
  obtain ⟨n, hn⟩ := sanitizeNow_is_finalize text sep ml p pe
  rw [hn] at h
  have := finalize_head h
  unfold isDS at this
  constructor <;> intro e <;> subst e <;> simp at this

theorem sanitizeNow_no_trailing_dot_space (text sep : List Char) (ml : Nat) (p : Platform)
    (pe : Bool) {c : Char} (h : (sanitizeNow text sep ml p pe).getLast? = some c) :
    c ≠ '.' ∧ c ≠ ' ' := by
  obtain ⟨n, hn⟩ := sanitizeNow_is_finalize text sep ml p pe
  rw [hn] at h
  have := finalize_last h
  unfold isDS at this
  constructor <;> intro e <;> subst e <;> simp at this

theorem sanitizeNow_not_dot (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) :
    sanitizeNow text sep ml p pe ≠ ['.'] := by
  intro h
  have := sanitizeNow_no_leading_dot_space text sep ml p pe (c := '.') (by rw [h]; rfl)
  exact this.1 rfl

theorem sanitizeNow_not_dotdot (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) :
    sanitizeNow text sep ml p pe ≠ ['.', '.'] := by
  intro h
  have := sanitizeNow_no_leading_dot_space text sep ml p pe (c := '.') (by rw [h]; rfl)
  exact this.1 rfl

/-! ### Character set -/

theorem stripSepKeep_sub (sep l : List Char) (c : Char) (h : c ∈ stripSepKeep sep l) :
    c ∈ l := by
  unfold stripSepKeep at h
  split at h
  · exact h
  · simp only at h
    split at h
    · exact List.mem_of_mem_take h
    · exact stripSepF_sub sep _ _ c h

theorem stripRound_sub (sep l : List Char) (c : Char) (h : c ∈ stripRound sep l) : c ∈ l := by
  unfold stripRound at h
  rw [rtrim_eq] at h
  exact stripSepKeep_sub sep l c (mem_of_mem_dropWhile (mem_of_mem_rtrim h))

theorem stripLoopF_sub (sep : List Char) :
    ∀ (n : Nat) (l : List Char) (c : Char), c ∈ stripLoopF sep n l → c ∈ l
  | 0, l, c, h => by simpa [stripLoopF] using h
  | n + 1, l, c, h => by
    unfold stripLoopF at h
    simp only at h
    split at h
    · exact stripRound_sub sep l c h
    · exact stripRound_sub sep l c (stripLoopF_sub sep n _ c h)

theorem cleanStemNow_good (p : Platform) (sep stem : List Char) (c : Char)
    (h : c ∈ cleanStemNow p sep stem) : Good p sep c := by
  unfold cleanStemNow stripLoop at h
  exact stemLoop_good p sep stem true c (stripLoopF_sub sep _ _ c h)

theorem markReserved_good (p : Platform) (sep r : List Char) (hr : ∀ c ∈ r, Good p sep c) :
    ∀ c ∈ markReserved p r, Good p sep c := by
  intro c hc
  unfold markReserved at hc
  split at hc
  · rcases List.mem_cons.mp hc with h | h
    · subst h; exact good_underscore p sep
    · exact hr c h
  · exact hr c hc

theorem append_good (p : Platform) (sep a b : List Char) (ha : ∀ c ∈ a, Good p sep c)
    (hb : ∀ c ∈ b, Good p sep c) : ∀ c ∈ a ++ b, Good p sep c := by
  intro c hc
  rcases List.mem_append.mp hc with h | h
  · exact ha c h
  · exact hb c h

theorem cons_underscore_good (p : Platform) (sep r : List Char) (hr : ∀ c ∈ r, Good p sep c) :
    ∀ c ∈ '_' :: r, Good p sep c := by
  intro c hc
  rcases List.mem_cons.mp hc with h | h
  · subst h; exact good_underscore p sep
  · exact hr c h

theorem filter_some {α : Type} {q : α → Bool} :
    ∀ {o : Option α} {e : α}, o.filter q = some e → o = some e
  | none, _, h => by simp [Option.filter] at h
  | some a, e, h => by
    simp only [Option.filter] at h
    split at h
    · exact h
    · simp at h

theorem recheck_good (p : Platform) (sep : List Char) (ext : Option (List Char)) (ml : Nat)
    (pe : Bool) (f0 : List Char) (hf0 : ∀ c ∈ f0, Good p sep c) :
    ∀ c ∈ recheck p (ext.map (cleanExt p)) ml pe f0, Good p sep c := by
  unfold recheck
  split
  · apply finalize_good
    apply applyMax_good p sep _ _ ml pe (cons_underscore_good p sep _ hf0)
    intro e he
    exact sext_good p sep ext e (filter_some he)
  · exact hf0

theorem pass_chars (sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) (t : List Char) :
    ∀ c ∈ pass sep ml p pe t, Good p sep c := by
  unfold pass
  simp only
  generalize split pe (rtrim isDS (collapse t)) = sp
  obtain ⟨stem, ext⟩ := sp
  simp only
  apply recheck_good p sep ext ml pe
  apply finalize_good
  apply applyMax_good p sep _ _ ml pe _ (sext_good p sep ext)
  exact append_good p sep _ _ (markReserved_good p sep _ (cleanStemNow_good p sep stem))
    (getD_good p sep ext)

/-- Every output character is from the separator or passes the platform's filter. -/
theorem sanitizeNow_chars (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) :
    ∀ c ∈ sanitizeNow text sep ml p pe, Good p sep c :=
  sanitizeNow_induct text sep ml p pe (fun o => ∀ c ∈ o, Good p sep c) (pass_chars sep ml p pe)

/-- P3/P4 and whitespace, as `sanitize_legal`: with a separator that passes the filter, no
illegal, control or whitespace character. -/
theorem sanitizeNow_legal (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool)
    (hsep : ∀ c ∈ sep, dropped p c = false) :
    ∀ c ∈ sanitizeNow text sep ml p pe, dropped p c = false := by
  intro c hc
  rcases sanitizeNow_chars text sep ml p pe c hc with h | h
  · exact hsep c h
  · exact h

/-- P3/P4 for every separator the library accepts (`validate_separator`): no illegal and
no control character. The separator `" "` is accepted, so a space can stay inside the
name; it is the only whitespace that can. -/
theorem sanitizeNow_legal_of_sepOK (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool)
    (hsep : sepOK p sep = true) :
    ∀ c ∈ sanitizeNow text sep ml p pe, illegal p c = false ∧ isControl c = false := by
  intro c hc
  rcases sanitizeNow_chars text sep ml p pe c hc with h | h
  · simp only [sepOK, Bool.or_eq_true, beq_iff_eq, List.all_eq_true] at hsep
    rcases hsep with hs | hs
    · subst hs
      simp only [List.mem_cons, List.not_mem_nil, or_false] at h
      subst h
      cases p <;> decide
    · have hc' := hs c h
      simp only [sepChar, Bool.and_eq_true, decide_eq_true_eq, Bool.not_eq_true'] at hc'
      obtain ⟨⟨⟨⟨h1, h2⟩, _⟩, _⟩, h5⟩ := hc'
      refine ⟨h5, ?_⟩
      cases hk : isControl c
      · rfl
      · simp only [isControl, Bool.or_eq_true, decide_eq_true_eq, Bool.and_eq_true] at hk
        omega
  · simp only [dropped, Bool.or_eq_false_iff] at h
    exact h.1

/-! ### Length -/

theorem finalize_length_le {n : List Char} {ml : Nat} (hml : 0 < ml) (h : n.length ≤ ml) :
    (finalize n).length ≤ ml := by
  have := finalize_length n
  omega

theorem recheck_length (p : Platform) (sext : Option (List Char)) (ml : Nat) (pe : Bool)
    (f0 : List Char) (hml : 0 < ml) (h : f0.length ≤ ml) :
    (recheck p sext ml pe f0).length ≤ ml := by
  unfold recheck
  split
  · exact finalize_length_le hml (applyMax_length _ _ ml pe hml)
  · exact h

theorem pass_length (sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) (t : List Char)
    (hml : 0 < ml) : (pass sep ml p pe t).length ≤ ml := by
  unfold pass
  exact recheck_length _ _ ml pe _ hml (finalize_length_le hml (applyMax_length _ _ ml pe hml))

theorem sanitizeNow_length (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool)
    (hml : 0 < ml) : (sanitizeNow text sep ml p pe).length ≤ ml :=
  sanitizeNow_induct text sep ml p pe (fun o => o.length ≤ ml)
    (fun t => pass_length sep ml p pe t hml)

/-! ### P8: never a device name, as Windows reads the name -/

theorem eqIgnore_cons {x y : Char} {xs ys : List Char} (h : x.toUpper ≠ y.toUpper) :
    eqIgnoreAsciiCase (x :: xs) (y :: ys) = false := by
  unfold eqIgnoreAsciiCase
  cases hb : ((x :: xs).map Char.toUpper == (y :: ys).map Char.toUpper)
  · rfl
  · exfalso
    have := beq_iff_eq.mp hb
    simp only [List.map_cons, List.cons.injEq] at this
    exact h this.1

/-- Every reserved name is non-empty and starts with a letter, not `_`, in either case. -/
theorem reserved_heads :
    reservedNames.all (fun r => r.head?.map Char.toUpper != some '_' && !r.isEmpty) = true := by
  decide

/-- The `_` prefix the code adds never starts a reserved name. -/
theorem isReserved_underscore (xs : List Char) : isReserved ('_' :: xs) = false := by
  unfold isReserved
  rw [List.any_eq_false]
  intro r hr h
  have hk := List.all_eq_true.mp reserved_heads r hr
  cases r with
  | nil => simp at hk
  | cons y ys =>
    have hy : '_'.toUpper ≠ y.toUpper := by
      intro e
      have h_ : y.toUpper = '_' := by rw [← e]; decide
      simp [h_] at hk
    rw [eqIgnore_cons hy] at h
    exact absurd h (by decide)

theorem take_cons_head {c : Char} {xs : List Char} {n : Nat} (h : 0 < n) :
    ∃ t, (c :: xs).take n = c :: t := by
  cases n with
  | zero => omega
  | succ k => exact ⟨xs.take k, rfl⟩

/-- `apply_max_length` keeps the first character whenever `max_length` is not 0. -/
theorem applyMax_head (c : Char) (xs : List Char) (ext : Option (List Char)) (ml : Nat)
    (pe : Bool) : ∃ t, applyMax (c :: xs) ext ml pe = c :: t := by
  unfold applyMax
  by_cases h0 : (ml == 0 || (c :: xs).length ≤ ml) = true
  · rw [if_pos h0]; exact ⟨xs, rfl⟩
  · rw [if_neg h0]
    have hml : 0 < ml := by
      simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or] at h0
      omega
    cases pe with
    | false => exact take_cons_head hml
    | true =>
      cases ext with
      | none => exact take_cons_head hml
      | some e =>
        simp only [if_true]
        by_cases h1 : e.length ≥ ml
        · rw [if_pos h1]; exact take_cons_head hml
        · rw [if_neg h1]
          obtain ⟨t, ht⟩ := take_cons_head (c := c) (xs := xs) (n := ml - e.length) (by omega)
          exact ⟨t ++ e, by rw [ht]; rfl⟩

theorem finalize_cons {c : Char} (hc : isDS c = false) (t : List Char) :
    ∃ u, finalize (c :: t) = c :: u := by
  unfold finalize
  have hd : (c :: t).dropWhile isDS = c :: t := by simp [List.dropWhile, hc]
  obtain ⟨u, hu⟩ := Lists.rtrim_cons_of_neg hc t
  simp only [hd, rtrim_eq, hu]
  exact ⟨u, by simp⟩

/-- A name the post-truncation branch returns (L516-521) starts with `_`, so Windows reads
no device name in it. -/
theorem winStem_post (f0 : List Char) (kept : Option (List Char)) (ml : Nat) (pe : Bool) :
    isReserved (winStem (finalize (applyMax ('_' :: f0) kept ml pe))) = false := by
  obtain ⟨t, ht⟩ := applyMax_head '_' f0 kept ml pe
  obtain ⟨u, hu⟩ := finalize_cons (c := '_') (by decide) t
  rw [ht, hu]
  unfold winStem
  simp only [rtrim_eq]
  obtain ⟨v, hv⟩ := Lists.rtrim_cons_of_neg (p := isDS) (c := '_') (by decide) u
  rw [hv]
  have hf : firstDotStem ('_' :: v) = '_' :: v.takeWhile (· != '.') := rfl
  rw [hf]
  obtain ⟨w, hw⟩ :=
    Lists.rtrim_cons_of_neg (p := (· == ' ')) (c := '_') (by decide) (v.takeWhile (· != '.'))
  rw [hw]
  exact isReserved_underscore w

/-- On a finished name (no trailing dot or space) Windows' view `winStem` is the code's
`windows_device_stem`. -/
theorem winStem_finalize (n : List Char) : winStem (finalize n) = deviceStem (finalize n) := by
  unfold winStem deviceStem
  rw [rtrim_eq isDS (finalize n), Lists.rtrim_of_getLast (fun c h => finalize_last h)]

theorem recheck_not_reserved (p : Platform) (sext : Option (List Char)) (ml : Nat) (pe : Bool)
    (n : List Char) (hp : windowsish p = true) :
    isReserved (winStem (recheck p sext ml pe (finalize n))) = false := by
  unfold recheck
  split
  · exact winStem_post _ _ ml pe
  · rename_i h
    rw [winStem_finalize]
    simp only [hp, Bool.true_and] at h
    simpa using h

theorem pass_not_reserved (sep : List Char) (ml : Nat) (p : Platform) (pe : Bool)
    (t : List Char) (hp : windowsish p = true) :
    isReserved (winStem (pass sep ml p pe t)) = false := by
  unfold pass
  exact recheck_not_reserved _ _ ml pe _ hp

/-- P8 for every input: on `universal` and `windows`, the output is not a reserved device
name, in any case, with any extension, after Windows' trailing dot and space strip. -/
theorem sanitizeNow_not_reserved (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool)
    (hp : windowsish p = true) : isReserved (winStem (sanitizeNow text sep ml p pe)) = false :=
  sanitizeNow_induct text sep ml p pe (fun o => isReserved (winStem o) = false)
    (fun t => pass_not_reserved sep ml p pe t hp)

/-! ### P9: a fixed point wherever the passes settle -/

theorem collapseAux_idem :
    ∀ (s : List Char) (r : Bool), collapseAux (collapseAux s r) false = collapseAux s r
  | [], r => by cases r <;> rfl
  | c :: cs, r => by
    by_cases hc : c = '.'
    · subst hc
      simp only [collapseAux, beq_self_eq_true, if_true]
      exact collapseAux_idem cs true
    · have hb : (c == '.') = false := beq_false_of_ne hc
      cases r with
      | true =>
        simp only [collapseAux, hb, beq_self_eq_true, if_true, Bool.false_eq_true, if_false]
        rw [collapseAux_idem cs false]
      | false =>
        simp only [collapseAux, hb, Bool.false_eq_true, if_false]
        rw [collapseAux_idem cs false]

/-- `collapse_dot_sequences` is idempotent. -/
theorem collapse_idem (s : List Char) : collapse (collapse s) = collapse s :=
  collapseAux_idem s false

/-- A pass opens with the dot collapse, so a collapse before it changes nothing. -/
theorem pass_collapse (sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) (t : List Char) :
    pass sep ml p pe (collapse t) = pass sep ml p pe t := by
  unfold pass
  rw [collapse_idem]

theorem settle_of_fixed (sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) (y : List Char)
    (h : pass sep ml p pe y = y) : ∀ n, settle sep ml p pe n y = y
  | 0 => rfl
  | n + 1 => by unfold settle; simp [h]

/-- P9 wherever the passes settled: if one more pass leaves the output unchanged, a second
call returns it unchanged. -/
theorem sanitizeNow_idem_of_settled (text sep : List Char) (ml : Nat) (p : Platform) (pe : Bool)
    (h : pass sep ml p pe (sanitizeNow text sep ml p pe) = sanitizeNow text sep ml p pe) :
    sanitizeNow (sanitizeNow text sep ml p pe) sep ml p pe = sanitizeNow text sep ml p pe := by
  generalize sanitizeNow text sep ml p pe = y at h ⊢
  unfold sanitizeNow
  rw [pass_collapse, h, settle_of_fixed sep ml p pe y h]

end Sanitizers.Filename
