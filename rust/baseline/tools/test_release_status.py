import unittest
import release_status as p


def documents():
    main=[f"| {i} | {i} title | {'Снят' if i=='T31' else 'Открыт' if i=='T24' else 'Частично'} | evidence |"
          for i in p.MAIN]
    p09=[f"| {i} | scenario | {'Открыт' if j in (18,29,40,41,46) else 'Частично'} | evidence |"
         for j,i in enumerate(p.P09,1)]
    spec="### 19.2. Чек-лист одной финальной поставки\n"+"\n".join(
        f"- [ ] Condition {i}" for i in range(p.FINAL_CONDITIONS))+"\n### 19.3. Other"
    return "\n".join(main+p09),spec


class ReleaseStatusTests(unittest.TestCase):
    def test_counts_distinguish_program_and_release(self):
        m,s=documents()
        r=p.summarize(m,s)
        self.assertEqual(r["routes"],dict(accepted=0,partial=41,open=1))
        self.assertEqual(r["p09"],dict(accepted=0,partial=41,open=5))
        self.assertEqual(r["unchecked_final_conditions"],20)
        self.assertEqual(len(r["p09_without_full_acceptance"]),46)
        self.assertEqual(r["final_conditions"],20)
        self.assertIsNone(r["engineering_completion_percent"])
        self.assertFalse(r["publication_authorized"])

    def test_deleted_duplicated_and_unapproved_removed_routes_refused(self):
        m,s=documents()
        for bad in (m.replace("| T24 |","| T99 |"),m+"\n"+m.splitlines()[0],
                    m.replace("T24 title | Открыт","T24 title | Снят"),
                    m.replace("T43.46 |","T43.45 |")):
            with self.assertRaises(ValueError):
                p.summarize(bad,s)

    def test_p09_parent_not_closed_early_and_final_checks_not_inferred(self):
        m,s=documents()
        with self.assertRaises(ValueError):
            p.summarize(m.replace("T43 title | Частично","T43 title | Принят"),s)
        r=p.summarize(m,s.replace("- [ ]","- [x]"))
        self.assertFalse(r["documentation_complete"])
        self.assertFalse(r["publication_authorized"])
        with self.assertRaises(ValueError):
            p.summarize(m,s.replace("- [ ] Condition 0",""))

    def test_added_or_duplicate_checklist_items_refused(self):
        m,s=documents()
        for changed in (s.replace("### 19.3.", "- [ ] Extra\n### 19.3."),
                        s.replace("- [ ] Condition 19", "- [ ] Condition 0")):
            with self.assertRaises(ValueError):
                p.summarize(m,changed)

    def test_even_complete_document_is_not_publication_authority(self):
        m,s=documents()
        r=p.summarize(m.replace("Частично","Принят").replace("Открыт","Принят"),
                      s.replace("- [ ]","- [x]"))
        self.assertTrue(r["documentation_complete"])
        self.assertFalse(r["actual_candidate_acceptance_verified"])
        self.assertFalse(r["publication_authorized"])


if __name__=="__main__":
    unittest.main()
