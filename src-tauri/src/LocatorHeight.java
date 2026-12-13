import java.io.*;
import java.util.*;

// Java Edition 1.21.3 only. Invoke the installed vanilla noise generator without opening a world.
class LocatorHeight {
    public static void main(String[] args) throws Exception {
        PrintStream output = System.out;
        System.setOut(System.err);
        ab.a();
        amb.a();
        var registry = ps.a();
        var settings = registry.d(mb.aR).b(edv.c);
        var plains = registry.d(mb.aI).b(dir.b);
        var generator = new edt(new div(plains), settings);
        var random = eee.a(registry, edv.c, Long.parseLong(args[0]));
        // Reuse the same vanilla fluid picker and surface predicate as getBaseHeight.
        var field=edt.class.getDeclaredField("f");
        field.setAccessible(true);
        var picker=(edc.a)((java.util.function.Supplier<?>)field.get(generator)).get();
        var state=edu.class.getDeclaredMethod("e");
        state.setAccessible(true);
        var solid=edq.a.a.e();
        var input = new BufferedReader(new InputStreamReader(System.in));
        Map<Long,Integer> cache = new HashMap<>();
        for (String line; (line = input.readLine()) != null;) {
            String[] parts=line.split(" ");
            // For projected mask pixels evaluate the actual block column, not
            // the nearest four-block skyline sample. Group work by noise chunk.
            if (parts[0].equals("SHORE")) {
                int n=(parts.length-1)/2;
                int[] xs=new int[n], zs=new int[n];
                char[] wet=new char[n];
                Arrays.fill(wet,'1');
                Map<Long,List<Integer>> chunks=new HashMap<>();
                for(int k=0;k<n;k++){
                    xs[k]=Integer.parseInt(parts[2*k+1]);
                    zs[k]=Integer.parseInt(parts[2*k+2]);
                    long key=((long)(xs[k]>>4)<<32) | ((zs[k]>>4)&0xffffffffL);
                    chunks.computeIfAbsent(key,unused->new ArrayList<>()).add(k);
                }
                for(List<Integer> group:chunks.values()){
                    int left=xs[group.get(0)]&~15, top=zs[group.get(0)]&~15;
                    var noise=new edu(4,random,left,top,settings.a().f(),(edk.c)Class.forName("edk$b").getEnumConstants()[0],settings.a(),picker,ees.a());
                    noise.f();
                    for(int cx=0;cx<4;cx++){
                        noise.b(cx);
                        for(int k:group){
                            int wx=xs[k],wz=zs[k];
                            if((wx-left)/4!=cx) continue;
                            search: for(int cy=47;cy>=15;cy--){
                                noise.b(cy,(wz-top)/4);
                                for(int dy=7;dy>=0;dy--){
                                    int y=cy*8-64+dy;
                                    if(y<=62) break search;
                                    noise.a(y,dy/8.0);
                                    noise.b(wx,(wx&3)/4.0);
                                    noise.c(wz,(wz&3)/4.0);
                                    dxv block=(dxv)state.invoke(noise);
                                    if(block==null || solid.test(block)){wet[k]='0';break search;}
                                }
                            }
                        }
                        noise.h();
                    }
                    noise.g();
                }
                output.println("SHORE "+new String(wet));
                output.flush();
                continue;
            }
            if(cache.size()>150000) cache.clear();
            int x=Integer.parseInt(parts[0]), z=Integer.parseInt(parts[1]);
            int radius=Integer.parseInt(parts[2]), step=Integer.parseInt(parts[3]);
            if ((x&3)!=0 || (z&3)!=0 || step!=4 || radius!=384) throw new IllegalArgumentException();
            StringBuilder heights=new StringBuilder("HEIGHT");
            for(int j=z-radius; j<=z+radius; j+=step) {
                for(int i=x-radius; i<=x+radius; i+=step) {
                    long key=((long)i<<32) | (j & 0xffffffffL);
                    Integer h=cache.get(key);
                    if(h==null) {
                        int left=i & ~15, top=j & ~15;
                        var noise=new edu(4,random,left,top,settings.a().f(),(edk.c)Class.forName("edk$b").getEnumConstants()[0],settings.a(),picker,ees.a());
                        noise.f();
                        for(int cx=0;cx<4;cx++) {
                            noise.b(cx);
                            for(int cz=0;cz<4;cz++) {
                                int wx=left+cx*4, wz=top+cz*4;
                                int height=-65;
                                // A column at each 4-block cell origin. Minecraft 1.21.3
                                // overworld has 48 vertical noise cells of 8 blocks.
                                search: for(int cy=47;cy>=0;cy--) {
                                    noise.b(cy,cz);
                                    for(int dy=7;dy>=0;dy--) {
                                        int y=cy*8-64+dy;
                                        noise.a(y,dy/8.0);
                                        noise.b(wx,0.0);
                                        noise.c(wz,0.0);
                                        dxv block=(dxv)state.invoke(noise);
                                        if(block==null || solid.test(block)) {height=y; break search;}
                                    }
                                }
                                cache.put(((long)wx<<32)|(wz&0xffffffffL),height);
                            }
                            noise.h();
                        }
                        noise.g();
                        h=cache.get(key);
                    }
                    heights.append(' ').append(h);
                }
            }
            output.println(heights);
            output.flush();
        }
        System.exit(0);
    }
}
