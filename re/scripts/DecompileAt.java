// 为给定地址（十六进制，逗号分隔）创建函数并反编译，写入输出文件。
// 参数: <输出文件> <地址,地址,...>
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.app.cmd.function.CreateFunctionCmd;
import ghidra.app.cmd.disassemble.DisassembleCommand;
import java.io.*;

public class DecompileAt extends GhidraScript {
  @Override public void run() throws Exception {
    String[] a = getScriptArgs();
    DecompInterface di = new DecompInterface();
    di.openProgram(currentProgram);
    try (PrintWriter w = new PrintWriter(new FileWriter(a[0]))) {
      for (String s : a[1].split(",")) {
        Address ad = toAddr(Long.parseLong(s.trim(), 16));
        if (getInstructionAt(ad) == null) new DisassembleCommand(ad, null, true).applyTo(currentProgram, monitor);
        Function f = getFunctionAt(ad);
        if (f == null) {
          Function c = getFunctionContaining(ad);
          if (c != null && !c.getEntryPoint().equals(ad)) {
            // 为从现有函数正文中拆出而创建新函数
          }
          new CreateFunctionCmd(ad).applyTo(currentProgram, monitor);
          f = getFunctionAt(ad);
        }
        w.println("// ===== " + s + (f == null ? " (函数创建失败)" : " " + f.getName()));
        if (f == null) continue;
        DecompileResults r = di.decompileFunction(f, 120, monitor);
        w.println(r.decompileCompleted() ? r.getDecompiledFunction().getC() : "// failed " + r.getErrorMessage());
      }
    }
  }
}
