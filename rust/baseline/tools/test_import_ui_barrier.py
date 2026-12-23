import copy
import unittest

from import_ui_barrier import expected_state, validate_retry, verify_barriers


class ImportBarrierTests(unittest.TestCase):
    def test_exact_visible_fields_and_rejections(self):
        nodes={"source":{"enabled":True,"offscreen":False,"help":r"C:\work\first"},
               "choose":{"enabled":True,"offscreen":False}}
        self.assertTrue(expected_state(nodes,"source","folder","first"))
        self.assertFalse(expected_state(nodes,"source","folder","second"))
        self.assertTrue(expected_state(nodes,"choose","opens-field","source"))
        self.assertFalse(expected_state(nodes,"source","saved-folder","first"))
        nodes["import.proceed"]={"enabled":True,"offscreen":False,"patterns":[10000]}
        self.assertTrue(expected_state(nodes,"source","saved-folder","first"))
        nodes["import.proceed"]["patterns"]=[]
        self.assertFalse(expected_state(nodes,"source","saved-folder","first"))
        nodes["source"]["offscreen"]=True
        self.assertFalse(expected_state(nodes,"choose","opens-field","source"))
        self.assertFalse(expected_state(nodes,"source","folder","first"))

    def test_barrier_rejects_old_revision_wrong_owner_or_extra_action(self):
        owner={"pid":13,"hwnd":17}
        spec=[("source","import.source","folder","first")]
        commands=[{"label":"source","request":{"op":"invoke","id":"import.source"}},
                  {"label":"barrier_source_snapshot_0","request":{"op":"snapshot"}}]
        nodes={2:{"import.source":{"enabled":True,"offscreen":False,"help":r"C:\work\first"}}}
        report={"transition_barriers":[dict(label="source",action=1,command=2,before=3,after=4,pid=13,hwnd=17)]}
        bindings={1:(13,17),2:(13,17)}
        verify_barriers(report,commands,nodes,owner,spec,bindings=bindings)
        for key,value in (("after",3),("pid",14),("action",2),("command",1)):
            altered=copy.deepcopy(report)
            altered["transition_barriers"][0][key]=value
            with self.assertRaises(ValueError):
                verify_barriers(altered,commands,nodes,owner,spec,bindings=bindings)
        with self.assertRaises(ValueError):
            verify_barriers(report,commands,nodes,owner,spec,bindings={1:(13,17),2:(14,17)})
        altered=copy.deepcopy(commands)
        altered[1]["request"]={"op":"invoke","id":"import.source"}
        with self.assertRaises(ValueError):
            verify_barriers(report,altered,nodes,owner,spec,bindings=bindings)

    def test_only_read_retry_is_accepted(self):
        ena={"ok":False,"error":"System.Windows.Automation.ElementNotAvailableException","hresult":-2147220991}
        commands=[{"label":"phase_snapshot_0","request":{"op":"snapshot"}},
                  {"label":"phase_snapshot_1","request":{"op":"snapshot"}}]
        replies=[{},ena,{"ok":True}]
        validate_retry(commands,1,replies,["phase"],[])
        for request,label in (({"op":"invoke"},"phase_snapshot_1"),({"op":"snapshot"},"phase_snapshot_2")):
            altered=copy.deepcopy(commands)
            altered[1]={"label":label,"request":request}
            with self.assertRaises(ValueError):
                validate_retry(altered,1,replies,["phase"],[])
        with self.assertRaises(ValueError):
            validate_retry(commands,1,[{},dict(ena,hresult=-1),{}],["phase"],[])


if __name__=="__main__":
    unittest.main()
