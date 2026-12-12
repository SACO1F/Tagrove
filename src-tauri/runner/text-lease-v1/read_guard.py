"""Experimental Python audit guard; not an OS-level/native-library sandbox."""
import sys,os
def install(paths):
    allowed={os.path.normcase(os.path.abspath(os.fspath(p))) for p in paths}
    def audit(event,args):
        if event=='open':
            path,mode,flags=args
            if isinstance(path,int):
                if path not in (0,1,2):raise PermissionError('UNAPPROVED_FD')
                return
            key=os.path.normcase(os.path.abspath(os.fsdecode(path)))
            if key not in allowed:raise PermissionError('UNAPPROVED_FILE')
            if flags&(os.O_WRONLY|os.O_RDWR|os.O_CREAT|os.O_TRUNC|os.O_APPEND) or (isinstance(mode,str) and any(x in mode for x in 'wax+')):raise PermissionError('READ_ONLY_ASSETS')
        elif event=='import' and args[1]:
            key=os.path.normcase(os.path.abspath(os.fsdecode(args[1])))
            if key not in allowed:raise PermissionError('UNAPPROVED_IMPORT')
    sys.addaudithook(audit)
