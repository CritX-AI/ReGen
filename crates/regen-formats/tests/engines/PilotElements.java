// SPDX-License-Identifier: Apache-2.0
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import org.omg.sysml.interactive.SysMLInteractive;
import org.omg.sysml.util.traversal.Traversal;
import org.omg.sysml.util.traversal.facade.impl.JsonElementProcessingFacade;

/** The Pilot's JSON export traversal, starting at the parsed file's unnamed root. */
class PilotElements {
    public static void main(String[] args) throws Exception {
        var kernel = SysMLInteractive.createInstance();
        kernel.loadLibrary(args[0]);
        var model = kernel.process(Files.readString(Path.of(args[1])));
        if (model.hasErrors() || model.getException() != null) {
            throw new IllegalArgumentException(model.toString());
        }
        if (args.length == 3) {
            var records = kernel.export(args[2], List.of());
            Files.writeString(Path.of("export.json"), records.toString());
            return;
        }
        var json = new JsonElementProcessingFacade();
        json.setIsIncludeDerived(true);
        new Traversal(json).visit(model.getRootElement());
        Files.writeString(Path.of("export.json"), json.toJson(true));
    }
}
